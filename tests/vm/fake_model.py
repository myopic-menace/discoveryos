"""A stand-in for Ollama and a web page to be clicked, for the "computer"
situation: Local AI's own eyes, hands and rules are tried for real, and only
the thinking is played by this file.

It "sees" as the real model does: from the picture it is sent. The page shows
one colored square at a time, and tells here where it was clicked.
"""
import http.server
import json
import re
import subprocess
import tempfile
import threading
import time

PORT = 8098
CHAT, EYES = "test-chat:latest", "qwen3-vl:8b"
WORDS = "48 comics: $191.52, isn't it?"
# Where the squares come, in hundredths of the page: corners, edges, middle.
SPOTS = [(50, 50), (4, 6), (94, 28), (5, 92), (92, 90), (71, 33)]
PAGE = """<!DOCTYPE html><meta charset=utf-8><title>Test page</title>
<style>body{margin:0;background:#fff;font:20px sans-serif}#s,#t{position:fixed;width:24px;height:24px;border:0;padding:0;background:#f0f}
#t{width:500px;height:44px;left:20%;top:45%;background:#0f0;color:#000;display:none;outline:0}</style>
<div id=s></div><input id=t autocomplete=off aria-label="Test words">
<script>
const spots=SPOTS;let i=0;
const tell=(o)=>fetch('/told',{method:'POST',body:JSON.stringify(o)});
const put=()=>{if(i>=spots.length){s.style.display='none';t.style.display='block';return}s.style.left=`calc(${spots[i][0]}% - 12px)`;s.style.top=`calc(${spots[i][1]}% - 12px)`};
addEventListener('mousedown',e=>{if(i<spots.length){const b=s.getBoundingClientRect();tell({n:i,dx:e.clientX-b.x-12,dy:e.clientY-b.y-12,hit:e.target===s&&e.button===0});if(e.target===s){i++;put()}}});
addEventListener('wheel',e=>tell({wheel:e.deltaY}));
t.addEventListener('keydown',e=>{if(e.key==='Enter')tell({typed:t.value})});
put();tell({open:[innerWidth,innerHeight,devicePixelRatio]});
</script>"""


# What a person shows once: two boxes and a button, by names that Firefox gives.
SHOW = """<!DOCTYPE html><meta charset=utf-8><title>Statements</title>
<style>body{margin:0;background:#fff}*{outline:0;border:0;padding:0}input,button{position:fixed;left:20%;width:420px;height:44px;font:20px sans-serif;color:#000}
#m{top:35%;background:#0f0}#p{top:50%;background:#0ff}#g{top:65%;width:160px;background:#f0f}</style>
<input id=m autocomplete=off aria-label=Month><input id=p type=password autocomplete=off aria-label="Your word"><button id=g>Get it</button>
<script>
const tell=(o)=>fetch('/told',{method:'POST',body:JSON.stringify(o)});
g.onclick=()=>{tell({got:m.value,secret:p.value});document.title='Statement ready'};
tell({open:[innerWidth,innerHeight,devicePixelRatio]});
</script>"""


def can(model):
    return ["completion", "tools"] + (["vision"] if model == EYES else [])


class Model:
    def __init__(self, page=f"http://10.0.2.2:{PORT}/page"):
        self.page = page     # its address, seen from the virtual computer
        self.told = []       # what the page said
        self.looks = 0
        self.saw = []        # the picture's size, and where the square was in it
        self.steps = []      # the steps asked for
        self.numbers = []    # the box's number, from the names Firefox gives
        self.asked = []      # what it was asked besides steps: the parts, the check
<<<<<<< HEAD
        self.said = []       # every question's words
=======
>>>>>>> origin/main
        self.job = 1
        self.wait = 0        # seconds to think over each step
        self.keep = None     # folder for the pictures it was sent
        me = self

        class Answers(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def send(self, body, kind="application/json"):
                b = body if isinstance(body, bytes) else body.encode()
                self.send_response(200)
                self.send_header("content-type", kind)
                self.send_header("content-length", str(len(b)))
                self.end_headers()
                self.wfile.write(b)

            def do_GET(self):
                name = [{"name": m, "model": m, "size": 4 << 30, "digest": m.encode().hex(), "modified_at": "2026-01-01T00:00:00Z", "capabilities": can(m),
                         "details": {"family": "qwen3vl", "parameter_size": "8.2B"}} for m in (CHAT, EYES)]
                if self.path == "/show":
                    self.send(SHOW, "text/html")
                elif self.path == "/page":
                    self.send(PAGE.replace("SPOTS", json.dumps(SPOTS)), "text/html")
                elif self.path in ("/api/tags", "/api/ps"):
                    self.send(json.dumps({"models": name}))
                elif self.path == "/api/version":
                    self.send('{"version":"0.40.0"}')
                else:
                    self.send("{}")

            def do_POST(self):
                d = json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)) or b"{}")
                if self.path == "/told":
                    me.told.append(d)
                    self.send("{}")
                elif self.path == "/api/show":
                    self.send(json.dumps({"capabilities": can(d.get("model")), "details": {"family": "qwen3vl"}, "model_info": {}}))
                elif self.path == "/api/chat":
                    self.send(json.dumps({"model": d.get("model"), "message": me.answer(d), "done": True, "done_reason": "stop"}) + "\n")
                else:
                    self.send('{"done":true,"response":""}\n')
        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Answers)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def answer(self, d):
        say = lambda t: {"role": "assistant", "content": t}  # noqa: E731
        msgs = d.get("messages") or [{}]
        said = "\n".join(m.get("content") or "" for m in msgs)
<<<<<<< HEAD
        self.said.append(said)
        # What was shown once: only its name and what changes are asked for.
        if "did a job on their computer once" in said:
            line = re.search("^(\\d+)\\. Type \u201c", said, re.M)
            return say(json.dumps({"name": "Monthly statement", "when": "get the statement of a month", "slips": [], "changes": [{"line": int(line[1]), "what": "the month"}] if line else []}))
        if "The red ring shows where" in said:
            return say(json.dumps({"pressed": "something in the ring"}))
        if "Two pictures of a person" in said:
            return say(json.dumps({"wrote": "", "where": "", "other": "", "secret": False}))
=======
>>>>>>> origin/main
        # The notepad of a long job, and the check before it calls it done.
        if "Split it into its parts" in said:
            self.asked.append("parts")
            return say(json.dumps({"parts": ["click each square", "type the words"]}))
        if "Check the work on a job" in said:
            self.asked.append("check")
<<<<<<< HEAD
            typed = any("typed" in t for t in self.told) or self.job == "show"
            seen = [len([t for t in self.told if t.get("hit")]) >= len(SPOTS), typed]
            n = len(re.findall(r"^\d+\. ", said.split("Its parts:")[-1].split("What was done")[0], re.M))
            return say(json.dumps({"parts": [{"n": i + 1, "seen": "the page told", "done": "yes" if (seen[i] if n == 2 else all(seen)) or self.job == "show" else "no"} for i in range(n)]}))
=======
            typed = any("typed" in t for t in self.told)
            seen = [len([t for t in self.told if t.get("hit")]) >= len(SPOTS), typed]
            n = len(re.findall(r"^\d+\. ", said.split("Its parts:")[-1].split("What was done")[0], re.M))
            return say(json.dumps({"parts": [{"n": i + 1, "seen": "the page told", "done": "yes" if (seen[i] if n == 2 else all(seen)) else "no"} for i in range(n)]}))
>>>>>>> origin/main
        pictures = [i for m in msgs for i in m.get("images", [])]
        if pictures:
            time.sleep(self.wait)
            s = self.step(pictures[-1], said)
            self.steps.append(s)
            return say(json.dumps(s))
        if msgs[-1].get("role") == "tool":
            return say("The tool said: " + msgs[-1].get("content", "")[:900])
        if any(t["function"]["name"] == "use_computer" for t in d.get("tools") or []):
            ask = {"task": msgs[-1].get("content", ""), **({"skill": "monthly-statement"} if self.job == "show" else {})}
            return {"role": "assistant", "content": "", "tool_calls": [{"function": {"name": "use_computer", "arguments": ask}}]}
        return say("No tool for the computer was offered.")

    def step(self, picture, said=""):
        """The next step, from the picture alone and what the page told."""
        import base64
        self.looks += 1
        with tempfile.NamedTemporaryFile(suffix=".jpg") as f:
            f.write(base64.b64decode(picture))
            f.flush()
            if self.keep:
                subprocess.run(["cp", f.name, f"{self.keep}/look-{self.looks:02d}.jpg"])
            size = subprocess.run(["identify", "-format", "%w %h", f.name], capture_output=True, text=True).stdout.split()
            raw = subprocess.run(["convert", f.name, "-depth", "8", "rgb:-"], capture_output=True).stdout
        w, h = int(size[0]), int(size[1])
        if self.job == 2:
            return {"action": "scroll", "direction": "down", "app": "Firefox", "x": 750, "y": 500}
        if self.job == "show":
            did = [x["action"] for x in self.steps]
            if sum("got" in t for t in self.told) > 1:
                return {"action": "done", "text": "The statement is there."}
            if not did:
                return {"action": "open", "app": self.page}
            if did[-1] == "click" and "type" not in did:
                return {"action": "type", "text": "June 2026", "app": "Firefox", "target": "the box"}
            at = middle(raw, w, h, (255, 0, 255) if "type" in did else (0, 255, 0))
            return {"action": "click", "x": round(at[0] / w * 1000, 1), "y": round(at[1] / h * 1000, 1), "target": "Get it" if "type" in did else "the box", "app": "Firefox", "undoable": True} if at else {"action": "wait"}
        if any("typed" in t for t in self.told):
            return {"action": "done", "text": "All six squares are clicked and the words are in."}
        if not any("open" in t for t in self.told):
            return {"action": "wait"} if self.steps else {"action": "open", "app": self.page}
        for color, what in (((255, 0, 255), "square"), ((0, 255, 0), "box")):
            at = middle(raw, w, h, color)
            if at:
                self.saw.append((w, h, what, at))
                x, y = (round(at[0] / w * 1000, 1), round(at[1] / h * 1000, 1))
                last = self.steps[-1]
                if what == "square":
                    return {"action": "click", "x": x, "y": y, "target": "the square", "app": "Firefox", "undoable": True}
                if last.get("target") != "the box" and last["action"] == "click":
                    s = {"action": "click", "x": x, "y": y, "target": "the box", "app": "Firefox", "undoable": True}
                    named = re.search(r"^(\d+) text box \u201cTest words\u201d", said, re.M)
                    if named:
                        # Its number alone: the place is Firefox's to tell.
                        self.numbers.append(int(named[1]))
                        s.update(number=int(named[1]), x=5, y=5)
                    return s
                if last["action"] == "click":
                    return {"action": "type", "text": WORDS, "app": "Firefox", "target": "the box"}
                return {"action": "key", "keys": "enter", "app": "Firefox"}
        return {"action": "wait"}


def middle(raw, w, h, color):
    """The middle of everything in this color, or None."""
    n = sx = sy = 0
    for y in range(0, h, 2):
        row = raw[y * w * 3:(y + 1) * w * 3]
        for x in range(0, w, 2):
            if all(abs(row[x * 3 + k] - color[k]) < 60 for k in range(3)):
                n, sx, sy = n + 1, sx + x, sy + y
    return (sx / n, sy / n) if n >= 12 else None
