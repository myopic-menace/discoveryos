#!/usr/bin/env python3
"""Which engine and settings answer quickest for a big local AI model here?

Runs the model Local AI already has (Qwen4 35B-A3B unless told otherwise) in
today's engine as it is, in the same engine with its cache for models bigger
than the graphics card, and in two other engines, and asks each the same
questions. Nothing of Local AI is changed: the other engines run from one
temporary folder, which is deleted at the end.

  python3 ai-speed-test.py              the whole test
  python3 ai-speed-test.py --model X    another model from `ollama list`
  python3 ai-speed-test.py --only today,llama
"""
import argparse, atexit, base64, hashlib, json, os, re, shutil, signal, socket, subprocess, sys, tarfile, tempfile, threading, time
import urllib.error, urllib.request
from pathlib import Path

OLLAMA = "http://127.0.0.1:11434"
# Fixed versions with their fingerprints: a changed file is never run.
LLAMA = ("https://github.com/ggml-org/llama.cpp/releases/download/b13808/llama-b13808-bin-ubuntu-vulkan-x64.tar.gz",
         "a94e4b79e1620dc929d5125a0b48a8efa43f2bf677ebe5178739711b64f235c7", 33)
STRATA = ("https://github.com/RustingStudio/RustingStrata/releases/download/v1.9.1/rustingstrata-linux-x86_64",
          "34d0b4ede304ce5f68183fc4b908d89a8a2f3165d9f3dd4b3ca996224cb22e1c", 42)
RESULT = Path.home() / "ai-speed-test-result.txt"
WORTH = 1.10  # an engine must be this much quicker before its answers are checked

# Two small pictures made for this test.
RECEIPT = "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"
SHAPES = "iVBORw0KGgoAAAANSUhEUgAAAaQAAAEsAgMAAADxwS8TAAAADFBMVEX/////AAAAgAAAAP8tJ1EZAAAEcElEQVR42u1cS46jMBB1m4zEAokcgSNwgEjNEWYz9+E+M4fwSH0AjgISuwnKLDqd5mPqBybQXW/RwRXi5/eq7BCE2xiFQqFQKBQKhUKhWB8v99cfP6fv3f5Iey3LacyGGL7NzEZMfvoQncbx19OU2a+nqTTlV9NkjcnWYIputxtS5MbEKzClV2PMzYV3L6qNMca8gkXu7ZbLdB29BtOUPrQ5qMiNp8yZTPXj6BJWU9pLmAO7zBYy5TPHq2sa6EiB6eSbUCymZNBy80Xu69dKzWPbZ6XmzdtX9v4KmZJR2wXTlCPtQY/ZEiaHaFxNU4QGTK++40N85yaonf0E2QVMOSHSK+9SzuQIKre8YrEjFwVMESm0hqaEZOhndccHqPKcFsvmet6jJkfLXek5CqLJenxkMkXk4EYzN/Ye7rQiElqZZLNdH/c3YTlzzGDKGdEtNNmZnK3PFM82jlsR2XzfZCbHmGVbaCrnW0fNkyVn7TiaYqBpwxX5qPOjulcC7YNqslDeDqophgJkpsIbbZ+kCbwHYUMW+SByzIqwoJ9kpooRDa4pBkM7zFOLz7IM7P6YtVeCMTJThwYtvGzs0b0CK5MYrvw9aqqwWAb3v0dNLZa7Ei59OlNHrPw5nO6v/34HcicT5KkQFHkvzGCqlnw7sZha9ko+INjlWt7BgRJZ4TmaCvllJZOpgtoWu9zkMLWkC+g1NHXDrhtDmE7AGxDSWx+O9+EXzsnRVfxR5nwa2NcEnX2p3DyuBZ/PynSnsNd758fRmwmr6SGKLYm9wp5Gr+GYunf//m6x+uPPUCkUCoVCoVAoFAqFQqFQcLHZHYdUdFMNxfQO1ceNyZeVmab3jeS7tphMpF1bq7i34K4kTxNp19YqeO3d061DurfojjjLPdquLRFGWc+BVj+bta9efnnP/dhhPtQ0KoJ0nmjkM9s92q6t972fUb2EaWyX3767mtQtYBp/1vtg7cPTi5yJtmurlk1twZ5jQm2iTKRdWxe8NnGm6Rg9o3bCqW1hBYkBU5eHzNOFMrUxJtKuLSddGS0yexxMnYdzLyFMbZzJN8DcrAWuppywiOBMDndrco4LpSmSu2sRJ6Jn5SnBF5GVmHK5ZosNzz3JPScfyVOeN8rxzEQLFpGD/+eXFZgSUmhHmhxVxhbu5QsWRq297ZjcgiVY3VOmb8VUeE9o1b1vy1R5TxhEfUVTqHvzM6d4jiZPKrtdu4fv2trQvXbBumiR5LfHrnJ815Yva9W+NbX4xC3kM9vC3nTmWRVRyYdiYSdarOhbGVMlrywmU4vmu5MPhVvlhfhLxYIj7jA7O2ntFcFWvTFThWahFQ/Fgh8ssKlcSZnAXVs+8kK8RlToiN+woRCZWnTEnXRij5gIu7YK4SWaBarNP+I3mXkTpma2PDz2VUuYCLu2zshQqEwN2k+DDYW6wuK7tu7vNMVCJnzX1vsZ3Zm37nlG3pyuyOMezbnmP0/jO79DnyppBM+d6G93ZVKmIzIpFAqFQqFQKBSK74T/0Ir1AvL6US4AAAAASUVORK5CYII="

work = None        # the temporary folder
running = []       # programs this script started
runner = []        # ["sudo", "-u", "ollama"] when only that user may read the models
lines = []         # the result, as it grows
args = None


def say(text=""):
    print(text, flush=True)


def bad(text):
    say("\n" + text)
    sys.exit(1)


# ---- Talking to the engines ----------------------------------------------
def http(url, body=None, timeout=30):
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(url, data, {"Content-Type": "application/json"})
    # Never through a proxy: these are all on this computer.
    return urllib.request.build_opener(urllib.request.ProxyHandler({})).open(req, timeout=timeout)


def get(url, body=None, timeout=30):
    with http(url, body, timeout) as r:
        return json.loads(r.read() or b"{}")


class Setup:
    """One engine with one set of settings, and how it did."""

    def __init__(self, key, name, kind, start=None, options=None, base=OLLAMA):
        self.key, self.name, self.kind, self.start, self.options, self.base = key, name, kind, start, options or {}, base
        self.read = self.write = self.follow = self.vram = self.ram = self.load = 0.0
        self.right, self.missed, self.quality_secs, self.error, self.note = None, [], 0, "", ""

    def turn(self):
        """Seconds for an ordinary answer in a chat: 1,000 new tokens read, 500
        written, and the wait for the next question."""
        return 1000 / self.read + 500 / self.write + self.follow if self.read and self.write else 1e9


def ask(s, messages, think=False, tools=None, most=400, timeout=900):
    """One question. Everything is timed here, the same way for every engine."""
    t0 = time.time()
    first = last = None
    text, thought, calls, n_in, n_out, end = "", "", [], 0, 0, ""
    if s.kind == "ollama":
        msgs = []
        for m in messages:
            m = dict(m)
            if m.get("tool_calls"):
                m["tool_calls"] = [{"id": c["id"], "function": c["function"]} for c in m["tool_calls"]]
            msgs.append(m)
        body = {"model": args.model if s.base == OLLAMA else "speedtest", "messages": msgs, "stream": True, "think": think, "keep_alive": "30m",
                "options": dict(s.options, temperature=0, seed=7, num_predict=most)}
        if tools:
            body["tools"] = tools
        with http(s.base + "/api/chat", body, timeout) as r:
            for line in r:
                v = json.loads(line)
                if v.get("error"):
                    raise RuntimeError(v["error"])
                m = v.get("message") or {}
                if m.get("content") or m.get("thinking") or m.get("tool_calls"):
                    last = time.time()
                    first = first or last
                text += m.get("content") or ""
                thought += m.get("thinking") or ""
                for c in m.get("tool_calls") or []:
                    calls.append((c["function"]["name"], c["function"].get("arguments") or {}))
                if v.get("done"):
                    n_in, n_out, end = v.get("prompt_eval_count", 0), v.get("eval_count", 0), v.get("done_reason", "")
    else:
        msgs = []
        for m in messages:
            m = dict(m)
            if m.get("images"):
                m["content"] = [{"type": "image_url", "image_url": {"url": "data:image/png;base64," + p}} for p in m.pop("images")] + [{"type": "text", "text": m["content"]}]
            if m.get("tool_calls"):
                m["tool_calls"] = [{"id": c["id"], "type": "function", "function": {"name": c["function"]["name"], "arguments": json.dumps(c["function"]["arguments"])}} for c in m["tool_calls"]]
            msgs.append(m)
        body = {"model": s.options.get("model", "x"), "messages": msgs, "stream": True, "stream_options": {"include_usage": True}, "temperature": 0, "seed": 7, "max_tokens": most,
                "chat_template_kwargs": {"enable_thinking": think}}
        if tools:
            body["tools"] = tools
        parts = {}
        with http(s.base + "/v1/chat/completions", body, timeout) as r:
            for line in r:
                if not line.startswith(b"data:") or line.strip() == b"data: [DONE]":
                    continue
                v = json.loads(line[5:])
                if v.get("error"):
                    raise RuntimeError(str(v["error"])[:300])
                if v.get("usage"):
                    n_in, n_out = v["usage"].get("prompt_tokens", 0), v["usage"].get("completion_tokens", 0)
                for c in v.get("choices") or []:
                    d = c.get("delta") or {}
                    if d.get("content") or d.get("reasoning_content") or d.get("tool_calls"):
                        last = time.time()
                        first = first or last
                    text += d.get("content") or ""
                    thought += d.get("reasoning_content") or ""
                    for t in d.get("tool_calls") or []:
                        p = parts.setdefault(t.get("index", 0), ["", ""])
                        f = t.get("function") or {}
                        p[0] += f.get("name") or ""
                        p[1] += f.get("arguments") or ""
                    end = c.get("finish_reason") or end
        for _, (name, a) in sorted(parts.items()):
            try:
                calls.append((name, json.loads(a or "{}")))
            except ValueError:
                calls.append((name, {"unreadable": a}))
    done = time.time()
    first, last = first or done, last or done
    return {"text": text.strip(), "thought": thought, "calls": calls, "in": n_in, "out": n_out, "end": end,
            "wait": first - t0, "writing": max(last - first, 1e-6), "total": done - t0}


# ---- Memory ---------------------------------------------------------------
def card():
    """The graphics card with the most memory of its own (AMD says so in /sys)."""
    best = None
    for d in Path("/sys/class/drm").glob("card[0-9]*/device/mem_info_vram_total"):
        size = int(d.read_text())
        if not best or size > best[0]:
            best = (size, d.parent)
    return best[1] if best else None


def vram():
    c = card()
    try:
        return int((c / "mem_info_vram_used").read_text()) / 2**30 if c else 0.0
    except OSError:
        return 0.0


def meminfo(what):
    return int(re.search(rf"^{what}:\s+(\d+)", Path("/proc/meminfo").read_text(), re.M).group(1)) / 2**20


class Watch(threading.Thread):
    """The most memory used while an engine is at work."""

    def __init__(self):
        super().__init__(daemon=True)
        self.v, self.free, self.on = 0.0, 1e9, True
        self.free0 = meminfo("MemAvailable")

    def run(self):
        while self.on:
            self.v, self.free = max(self.v, vram()), min(self.free, meminfo("MemAvailable"))
            time.sleep(0.5)


# ---- Starting and stopping -------------------------------------------------
def port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def fence(cmd):
    """The downloaded engines see the system read-only and no home folder."""
    if not shutil.which("bwrap"):
        return cmd
    f = ["bwrap", "--ro-bind", "/", "/", "--dev-bind", "/dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp", "--die-with-parent"]
    for d in ("/home", "/root"):
        if os.path.isdir(d):
            f += ["--tmpfs", d]
    f += ["--ro-bind", str(store), str(store)]  # wherever it is, the models can be read
    f += ["--bind", str(work), str(work)]
    return f + ["--"] + cmd


def launch(cmd, env, log, fenced=True):
    env = dict({k: v for k, v in os.environ.items() if k in ("PATH", "LANG")}, HOME=str(work / "home"), XDG_CACHE_HOME=str(work / "home/cache"),
               XDG_DATA_HOME=str(work / "home/data"), MESA_SHADER_CACHE_DIR=str(work / "home/mesa"), **env)
    cmd = runner + ["env"] + [f"{k}={v}" for k, v in env.items()] + (fence(cmd) if fenced else cmd)
    # A group of its own, not a session: sudo remembers the password per terminal.
    p = subprocess.Popen(cmd, stdout=open(log, "wb"), stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, process_group=0, cwd=str(work))
    running.append(p)
    return p


def stop(p):
    if p in running:
        running.remove(p)
    for sig, wait in ((signal.SIGTERM, 20), (signal.SIGKILL, 10)):
        if p.poll() is None:
            try:
                os.killpg(p.pid, sig)
            except PermissionError:
                subprocess.run(["sudo", "-n", "kill", f"-{int(sig)}", "--", f"-{p.pid}"], stderr=subprocess.DEVNULL)
            except ProcessLookupError:
                pass
            try:
                p.wait(wait)
            except subprocess.TimeoutExpired:
                continue
    for _ in range(20):  # the graphics card takes a moment to give memory back
        before = vram()
        time.sleep(0.5)
        if abs(vram() - before) < 0.05:
            break


def wait_ready(p, url, secs, log):
    end = time.time() + secs
    while time.time() < end:
        if p.poll() is not None:
            break
        try:
            with http(url, timeout=3) as r:
                if r.status == 200:
                    return
        except (OSError, urllib.error.URLError):
            time.sleep(0.5)
    raise RuntimeError("it did not start: " + reason(log))


def reason(log):
    text = Path(log).read_text(errors="replace").splitlines() if os.path.exists(log) else []
    marks = [t for t in text if re.search(r"error|fail|refus|abort|out of memory|unsupported", t, re.I)]
    marks = [t for t in marks if "exiting due to" not in t] or marks
    return (marks or text or ["no reason given"])[-1].strip()[:200]


def cleanup():
    for p in list(running):
        stop(p)
    if work and work.exists():
        shutil.rmtree(work, ignore_errors=True)
        if work.exists() and runner:
            subprocess.run(["sudo", "-n", "rm", "-rf", "--", str(work)])


def unload():
    """Local AI's own engine lets go of its models, as it does by itself after a while."""
    for m in get(OLLAMA + "/api/ps").get("models") or []:
        get(OLLAMA + "/api/generate", {"model": m["name"], "keep_alive": 0}, 120)
    for _ in range(60):
        if not get(OLLAMA + "/api/ps").get("models"):
            time.sleep(1)
            return
        time.sleep(0.5)


def fetch(what, dest):
    url, want, mb = what
    say(f"  Downloading {url.split('/')[4]} ({mb} MB)...")
    h = hashlib.sha256()
    with urllib.request.urlopen(url, timeout=60) as r, open(dest, "wb") as f:
        while chunk := r.read(1 << 20):
            f.write(chunk)
            h.update(chunk)
    if h.hexdigest() != want:
        raise RuntimeError("the download is not the file it should be, so it was not run")


# ---- The model's files -----------------------------------------------------
store = None  # the folder with Ollama's blobs


def model_files():
    """The files of the model Ollama has: its parts, and the part that sees pictures."""
    global store
    show = get(OLLAMA + "/api/show", {"model": args.model})
    froms = re.findall(r"^FROM\s+\"?(/[^\"\n]+)\"?", show.get("modelfile", ""), re.M)
    if not froms:
        bad(f"Couldn't find where {args.model} is kept.")
    store = Path(froms[0]).parent.parent
    return show


def head(path, n=1 << 16):
    if os.access(path, os.R_OK):
        with open(path, "rb") as f:
            return f.read(n)
    return subprocess.run(runner + ["head", "-c", str(n), str(path)], capture_output=True).stdout


def read_manifest():
    name, _, tag = args.model.partition(":")
    parts = name.split("/")
    if len(parts) == 1:
        parts = ["library"] + parts
    if len(parts) == 2:
        parts = ["registry.ollama.ai"] + parts
    hosts = [parts[0]] + (["ollama.com"] if parts[0] == "registry.ollama.ai" else [])
    for d in ("manifests-v2", "manifests"):
        for h in hosts:
            raw = head(store / d / h / Path(*parts[1:]) / (tag or "latest"), 1 << 20)
            if raw:
                m = json.loads(raw)
                if m.get("layers"):
                    return m
    bad(f"Couldn't read which files belong to {args.model}.")


def lay_out(manifest):
    """Links with the names the other engines expect. Nothing is copied."""
    blob = lambda l: store / "blobs" / l["digest"].replace(":", "-")
    model = [blob(l) for l in manifest["layers"] if l["mediaType"].endswith("image.model")]
    eyes = [blob(l) for l in manifest["layers"] if l["mediaType"].endswith("image.projector")]
    d = work / "model"
    d.mkdir()
    names = ["model.gguf"] if len(model) == 1 else [f"model-{i + 1:05d}-of-{len(model):05d}.gguf" for i in range(len(model))]
    for n, f in zip(names, model):
        (d / n).symlink_to(f)
    if eyes:
        (d / "mmproj.gguf").symlink_to(eyes[0])
    # Ollama's own folder, seen through links: a second Ollama may write there without touching the real one.
    o = work / "ollama"
    (o / "blobs").mkdir(parents=True)
    digests = {l["digest"] for l in manifest["layers"] + [manifest["config"]]}
    for x in digests:
        (o / "blobs" / x.replace(":", "-")).symlink_to(store / "blobs" / x.replace(":", "-"))
    m = o / "manifests/registry.ollama.ai/library/speedtest"
    m.mkdir(parents=True)
    (m / "latest").write_text(json.dumps(manifest))
    return d / names[0], (d / "mmproj.gguf" if eyes else None)


def service():
    """The settings Local AI's engine runs with."""
    env = {}
    try:
        out = subprocess.run(["systemctl", "show", "ollama.service", "-p", "Environment", "--value"], capture_output=True, text=True).stdout
        import shlex
        for kv in shlex.split(out):
            k, _, v = kv.partition("=")
            env[k] = v
    except (OSError, ValueError):
        pass
    return env


# ---- The questions ---------------------------------------------------------
def report(seed, days):
    """A long made-up logbook, different for each seed."""
    import random
    r = random.Random(seed)
    who, what = ["Ines", "Tomas", "Greta", "Bilal", "Yuki", "Owen"], ["repainted the railing", "counted the gulls", "oiled the winch", "mended a net", "logged the tide", "swept the stairs"]
    return " ".join(f"Day {n}: {r.choice(who)} {r.choice(what)}, {r.randint(2, 98)} boats passed and the wind blew from {r.choice(['north', 'south', 'east', 'west'])} at {r.randint(3, 40)} knots." for n in range(1, days + 1))


def fn(name, about, **props):
    return {"type": "function", "function": {"name": name, "description": about, "parameters": {"type": "object", "properties": {k: {"type": t, "description": d} for k, (t, d) in props.items()}, "required": list(props)}}}


TOOLS = [
    fn("get_weather", "The weather in a city on a date", city=("string", "City name"), date=("string", "Date as YYYY-MM-DD")),
    fn("add_event", "Put something in the calendar", title=("string", "What it is"), date=("string", "Date as YYYY-MM-DD"), time=("string", "24-hour time, HH:MM")),
    fn("convert_money", "Change an amount into another currency", amount=("number", "How much"), source=("string", "Three-letter code"), target=("string", "Three-letter code")),
]


def number(want):
    """The last number of the answer is the right one."""
    def check(a):
        found = re.findall(r"-?\d[\d,]*(?:\.\d+)?", a["text"].replace("\u2212", "-"))
        return bool(found) and abs(float(found[-1].replace(",", "")) - want) < 1e-6
    return check


def has(*words):
    return lambda a: all(re.search(rf"(?<!\w){re.escape(w)}(?!\w)", a["text"], re.I) for w in words)


def called(*want):
    def check(a):
        if len(a["calls"]) != len(want):
            return False
        for (name, given), (wname, wargs) in zip(sorted(a["calls"], key=str), sorted(want, key=str)):
            if name != wname or any(str(given.get(k, "")).strip().lower().removesuffix(".0") != str(v).lower() for k, v in wargs.items()):
                return False
        return True
    return check


def as_json(want):
    def check(a):
        try:
            return json.loads(re.sub(r"^```\w*\n|\n```$", "", a["text"])) == want
        except ValueError:
            return False
    return check


def user(text, *pictures):
    return [{"role": "user", "content": text, **({"images": list(pictures)} if pictures else {})}]


def questions():
    n = "End with the number alone on the last line."
    log = report(99, 170).replace("Day 61:", "Day 61: the spare key was hidden under the blue anchor;")
    tool_talk = user("How much is 250 dollars in euros?") + [
        {"role": "assistant", "content": "", "tool_calls": [{"id": "call_1", "function": {"name": "convert_money", "arguments": {"amount": 250, "source": "USD", "target": "EUR"}}}]},
        {"role": "tool", "tool_call_id": "call_1", "tool_name": "convert_money", "content": '{"result": 213.75, "currency": "EUR"}'}]
    # name, messages, thinks first, tools, room to answer, check
    return [
        ("sum", user(f"What is 48,217 x 36 - 1,905? {n}"), True, None, 5000, number(1733907)),
        ("trains", user(f"A train leaves at 09:40 at 84 km/h. A second one leaves the same station at 10:25 on the same track at 120 km/h. How many minutes after 10:25 does the second catch the first? {n}"), True, None, 5000, number(105)),
        ("counting", user(f"How many whole numbers from 1 to 1000 can be divided by 3 or 5 but not by 15? {n}"), True, None, 5000, number(401)),
        ("chance", user(f"A bag has 5 red and 7 blue marbles. Three are drawn without putting any back. The chance that exactly two are red is a/b in lowest terms. What is a + b? {n}"), True, None, 5000, number(29)),
        ("code", user(f"What does this Python program print?\n\ndef f(n):\n    s = 0\n    while n:\n        n, d = divmod(n, 7)\n        s = s * 3 + d\n    return s\nprint(f(12345))\n\n{n}"), True, None, 5000, number(code_answer(12345))),
        ("bug", user("This should return the second largest different number, but is wrong for [5, 5, 3]:\n\ndef second(a):\n    a = sorted(a)\n    return a[-2]\n\nWhat does it return for [5, 5, 3] now, and what should it return? Answer exactly in the form: now X, should be Y"), False, None, 200, lambda a: bool(re.search(r"now\W*5\W+should be\W*3", a["text"], re.I))),
        ("logic", user("Ann, Ben and Cy each own one pet: a cat, a dog or a fish. Ann is allergic to fur. Ben's pet does not bark. Who owns the dog? Answer with the name only."), False, None, 50, has("Cy")),
        ("facts", user("Which planet has the moon Triton, and which element has the symbol W? One short sentence."), False, None, 100, has("Neptune", "tungsten")),
        ("format", user('Turn this into JSON with the keys name, age and city, and write only the JSON: "Mara Lind, who is 42, lives in Oslo."'), False, None, 100, as_json({"name": "Mara Lind", "age": 42, "city": "Oslo"})),
        ("language", user("Translate into French, and write only the translation: The library is closed on Sundays."), False, None, 60, lambda a: bool(re.search(r"biblioth\u00e8que.*ferm\u00e9e.*dimanche", a["text"], re.I))),
        ("long text", user(f"{log}\n\nWhere was the spare key hidden? A few words only."), False, None, 60, has("anchor")),
        ("receipt", user("Read this receipt. How much was the plum cake, and what is the total? Give both numbers.", RECEIPT), False, None, 150, has("6.75", "12.55")),
        ("shapes", user("How many circles, and how many squares, are in this picture? Answer in the form: circles N, squares N", SHAPES), False, None, 60, lambda a: bool(re.search(r"circles\W*3\W+squares\W*2", a["text"], re.I))),
        ("one tool", user("What will the weather be in Lisbon on 3 March 2027?"), False, TOOLS, 400, called(("get_weather", {"city": "Lisbon", "date": "2027-03-03"}))),
        ("two tools", user("Put 'Dentist' in my calendar for 14 January 2027 at half past three in the afternoon, and tell me what 80 GBP is in JPY."), False, TOOLS, 500, called(("add_event", {"title": "Dentist", "date": "2027-01-14", "time": "15:30"}), ("convert_money", {"amount": 80, "source": "GBP", "target": "JPY"}))),
        ("no tool", user("Write one word that rhymes with 'light'."), False, TOOLS, 60, lambda a: not a["calls"] and 0 < len(a["text"]) < 60),
        ("tool answer", tool_talk, False, TOOLS, 150, lambda a: "213.75" in a["text"] and not a["calls"]),
    ]


def code_answer(n):
    s = 0
    while n:
        n, d = divmod(n, 7)
        s = s * 3 + d
    return s


# ---- The test ---------------------------------------------------------------
def begin(s):
    s.watch = Watch()  # first, so finish() has it whatever goes wrong
    unload()
    s.watch.free0 = meminfo("MemAvailable")
    s.watch.start()
    t = time.time()
    s.proc = s.start(s) if s.start else None
    ask(s, user("Say hello."), most=20)
    s.load = time.time() - t


def finish(s):
    s.watch.on = False
    s.vram, s.ram = max(s.vram, s.watch.v), max(s.ram, s.watch.free0 - s.watch.free)
    if s.proc:
        stop(s.proc)
    else:
        unload()


def speed(s):
    ask(s, user("Write a story of 200 words about a lighthouse."), most=args.words // 2)  # not counted: the engine settles in
    talk = user(report(1, args.days) + "\n\nIn about 250 words, summarise this logbook.")
    a = ask(s, talk, most=args.words)
    s.read = a["in"] / a["wait"]
    talk += [{"role": "assistant", "content": a["text"]}, {"role": "user", "content": "Now say the same in one sentence."}]
    b = ask(s, talk, most=60)
    s.follow = b["wait"]
    c = ask(s, user("Explain to a curious adult how a refrigerator moves heat, in about 300 words."), most=args.words)
    d = ask(s, user("Write a Python program that keeps a small address book in a JSON file, with commands to add, find and delete people."), most=args.words)
    written = [x for x in (a, c, d) if x["out"] > 20]
    s.write = sum(x["out"] for x in written) / sum(x["writing"] for x in written) if written else 0


def quality(s):
    qs = questions()
    t = time.time()
    s.right, s.missed = 0, []
    for name, msgs, think, tools, most, check in qs:
        if args.quick and think:
            most = 80
        try:
            a = ask(s, msgs, think, tools, most)
            good = bool(check(a))
            got = a["text"][-90:].replace("\n", " ") or str(a["calls"])[:90] or f"nothing ({a['end']})"
        except (OSError, RuntimeError, ValueError) as e:
            good, got = False, str(e)[:90]
        s.right += good
        if not good:
            s.missed.append((name, got))
        say(f"    {'right' if good else 'WRONG'}  {name}")
    s.quality_secs = time.time() - t


def attempt(s, also_quality=False):
    say(f"\n{s.name}")
    s.proc = None
    try:
        begin(s)
        if also_quality is not None and not s.read:
            speed(s)
            say(f"  reads {s.read:,.0f} and writes {s.write:.1f} tokens a second")
        if also_quality:
            say("  Checking its answers:")
            quality(s)
            say(f"  {s.right} right, in {s.quality_secs / 60:.1f} minutes")
    except (OSError, RuntimeError, ValueError, KeyError, urllib.error.URLError) as e:
        detail = e.read().decode(errors="replace")[:200] if isinstance(e, urllib.error.HTTPError) else str(e)
        s.error = (detail or type(e).__name__).replace("\n", " ")
        say(f"  Didn't work: {s.error}")
    finally:
        finish(s)
    show(False)


def start_ollama(env, cache):
    def go(s):
        p = port()
        s.base, log = f"http://127.0.0.1:{p}", work / f"{s.key}.log"
        e = dict(service_env, **env, OLLAMA_HOST=f"127.0.0.1:{p}", OLLAMA_MODELS=str(work / "ollama"), OLLAMA_NOPRUNE="1", OLLAMA_NO_CLOUD="1")
        for k in [k for k, v in e.items() if v is None]:
            del e[k]
        e = {k: v for k, v in e.items() if k not in ("HOME", "PATH")}
        proc = launch([args.ollama, "serve"], e, log, fenced=False)
        s.log = log
        wait_ready(proc, s.base + "/api/version", 60, log)
        s.proc = proc
        return proc
    return go


def start_llama(extra, env=None):
    def go(s):
        exe = work / "llama/llama-server"
        if not exe.exists():
            fetch(LLAMA, work / "llama.tar.gz")
            with tarfile.open(work / "llama.tar.gz") as t:
                t.extractall(work / "unpack", filter="data")
            next((work / "unpack").iterdir()).rename(work / "llama")
        p = port()
        s.base, s.log = f"http://127.0.0.1:{p}", work / f"{s.key}.log"
        cmd = [str(exe), "-m", str(model), "--host", "127.0.0.1", "--port", str(p), "-c", str(ctx), "-np", "1", "--jinja", "--offline", "--no-webui", "-lv", "4"] + extra
        if eyes:
            cmd += ["--mmproj", str(eyes)]
        s.proc = proc = launch(cmd, env or {}, s.log)
        try:
            wait_ready(proc, s.base + "/health", 600, s.log)
        except RuntimeError as e:
            if "MTP" not in str(e):
                raise
            # This model can't guess ahead: without, then.
            stop(proc)
            i = cmd.index("--spec-type")
            s.proc = proc = launch(cmd[:i] + cmd[i + 4:], env or {}, s.log)
            wait_ready(proc, s.base + "/health", 600, s.log)
        return proc
    return go


def start_strata(extra):
    def go(s):
        exe = work / "strata"
        if not exe.exists():
            fetch(STRATA, exe)
            exe.chmod(0o755)
        p = port()
        s.base, s.log = f"http://127.0.0.1:{p}", work / f"{s.key}.log"
        s.options = {"model": model.stem}
        cmd = [str(exe), "serve", "--model", str(model), "--addr", f"127.0.0.1:{p}", "--ctx", str(ctx)] + (["--gpu", "--backend", "vulkan"] if not args.no_card else ["--fast-cpu"]) + extra
        if eyes:
            cmd += ["--mmproj", str(eyes)]
        # Long work is cut into slices the card's own watchdog is happy with.
        proc = launch(cmd, {"STRATA_NO_UPDATE_CHECK": "1", "STRATA_VK_ATTN_ADAPTIVE": "1"}, s.log)
        s.proc = proc
        wait_ready(proc, s.base + "/health", 600, s.log)
        return proc
    return go


def show(final):
    """The result, kept in a file from the first line on."""
    base = next((s for s in tried if s.key == "today"), None)
    out = [f"AI SPEED TEST 1  {args.model}  {time.strftime('%Y-%m-%d %H:%M')}{'' if final else '  (not finished)'}", facts,
           "setup | read tok/s | write tok/s | next question s | load s | card GB | memory GB | right"]
    for s in tried:
        if s.error and not s.write:
            out.append(f"{s.key} | failed: {s.error}")
            continue
        right = f"{s.right}/{len(questions())}" if s.right is not None else "-"
        out.append(f"{s.key} | {s.read:.0f} | {s.write:.1f} | {s.follow:.1f} | {s.load:.0f} | {s.vram:.1f} | {s.ram:.0f} | {right}" + (f" | then: {s.error}" if s.error else "") + (f" | {s.note}" if s.note else ""))
    for s in tried:
        for name, got in s.missed:
            out.append(f"missed by {s.key}: {name}: {got}")
    if final and base and base.write:
        good = [s for s in tried if s is not base and s.right is not None and base.right is not None and s.right >= base.right and not s.error]
        win = min(good, key=Setup.turn, default=None)
        if win and base.turn() / win.turn() >= WORTH:
            out.append(f"VERDICT: {win.name} is {base.turn() / win.turn():.1f} times as quick as today, with answers as good.")
        else:
            out.append("VERDICT: nothing was clearly quicker with answers as good. Today's setup stays.")
    RESULT.write_text("\n".join(out) + "\n")
    return "\n".join(out)


def cache_note(s):
    """Did the cache for big models really come into play?"""
    text = Path(s.log).read_text(errors="replace") if getattr(s, "log", None) and Path(s.log).exists() else ""
    m = re.findall(r"MoE cache size\s*=\s*([\d.]+) MiB", text)
    if m:
        s.note = f"cache {sum(map(float, m[-1:])) / 1024:.1f} GB"
    elif s.kind != "strata" and s.key.startswith(("ollama", "llama")):
        s.note = "no cache in use"


def main():
    global args, work, runner, model, eyes, ctx, service_env, tried, facts
    ap = argparse.ArgumentParser()
    ap.add_argument("--model", default="")
    ap.add_argument("--only", default="", help="today,ollama,llama,strata")
    # For trying the script itself on a computer without a graphics card.
    ap.add_argument("--quick", action="store_true", help=argparse.SUPPRESS)
    ap.add_argument("--no-card", action="store_true", help=argparse.SUPPRESS)
    ap.add_argument("--yes", action="store_true", help=argparse.SUPPRESS)
    ap.add_argument("--ollama", default=shutil.which("ollama") or "/usr/bin/ollama", help=argparse.SUPPRESS)
    args = ap.parse_args()
    args.days, args.words = (40, 60) if args.quick else (240, 400)
    if os.geteuid() == 0 and not args.yes:
        bad("Run this as yourself, without sudo.")
    try:
        version = get(OLLAMA + "/api/version")["version"]
        have = [m["name"] for m in get(OLLAMA + "/api/tags")["models"]]
    except (OSError, urllib.error.URLError):
        bad("Local AI's engine isn't running. Restart the computer and try again.")
    if not args.model:
        fours = sorted((m for m in have if "qwen4" in m.lower()), key=lambda m: (m != "qwen4:35b-a3b", "unbound" in m, m))
        if not fours:
            bad("Qwen4 isn't on this computer yet. Get it in Local AI, Settings > Models, then run this again.")
        args.model = fours[0]
    elif args.model not in have:
        bad(f"{args.model} isn't here. There is: {', '.join(have)}")
    if subprocess.run(["pgrep", "-x", "local-ai"], capture_output=True).returncode == 0:
        bad("Please close Local AI first, then run this again.")
    if not args.no_card and not card():
        bad("This test is for a computer with an AMD graphics card, and none was found.")

    say(f"Speed test for {args.model}\n")
    say("  Uses the model you already have. Downloads 75 MB of other engines, deleted at the end.")
    say("  Takes about 30 to 45 minutes. The graphics card works hard: save your work, close games, and leave it be.")
    say("  Local AI's settings aren't touched. Ctrl+C stops it at any time and cleans up.")
    if not args.yes:
        try:
            input("\nPress Enter to start. ")
        except (EOFError, KeyboardInterrupt):
            sys.exit(0)

    show_info = model_files()
    if not os.access(store / "blobs", os.R_OK | os.X_OK) or not all(os.access(p, os.R_OK) for p in re.findall(r"^FROM\s+\"?(/[^\"\n]+)\"?", show_info["modelfile"], re.M)):
        say("\nThe model's files belong to Local AI's engine, so your password is needed to read them.")
        if subprocess.run(["sudo", "-v"]).returncode:
            bad("Without the password the other engines can't open the model.")
        runner[:] = ["sudo", "-n", "-u", "ollama"]

        def keep():
            while True:
                time.sleep(60)
                subprocess.run(["sudo", "-n", "-v"], stderr=subprocess.DEVNULL)
        threading.Thread(target=keep, daemon=True).start()

    work = Path(tempfile.mkdtemp(prefix="ai-speed-test-", dir="/var/tmp"))
    atexit.register(cleanup)
    for sig in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(sig, lambda *_: sys.exit(1))
    if shutil.disk_usage(work).free < 2 * 2**30:
        bad("There is less than 2 GB free on this computer. Make some room first.")
    (work / "home").mkdir()
    model, eyes = lay_out(read_manifest())
    if runner:
        for d in [work] + [p for p in work.rglob("*") if not p.is_symlink() and p.is_dir()]:
            d.chmod(0o777)

    service_env = service()
    ctx = int(service_env.get("OLLAMA_CONTEXT_LENGTH") or 32768)
    size = next((m["size"] for m in get(OLLAMA + "/api/tags")["models"] if m["name"] == args.model), 0)
    whole = meminfo("MemTotal") * 2**30 >= size * 2 + 8 * 2**30
    ours = {"draft_num_predict": 2, **({"use_mmap": False} if whole else {})}
    if "OLLAMA_CONTEXT_LENGTH" not in service_env:
        ours["num_ctx"] = ctx
    c = card()
    size_of_card = int((c / "mem_info_vram_total").read_text()) / 2**30 if c else 0
    drivers = subprocess.run(["pacman", "-Q", "mesa", "ollama-vulkan", "linux"], capture_output=True, text=True).stdout.split("\n") if shutil.which("pacman") else []
    facts = f"ollama {version}, llama.cpp {LLAMA[0].split('/')[-2]}, rustingstrata {STRATA[0].split('/')[-2]}; {' '.join(drivers).strip()}; card {size_of_card:.0f} GB ({vram():.1f} in use before), memory {meminfo('MemTotal'):.0f} GB; context {ctx}"

    fit = {"LLAMA_ARG_MOE_CACHE_FIT": "1"}
    big = dict(ours, num_batch=2048)
    tried = []
    plan = [
        ("today", Setup("today", "Local AI as it is today", "ollama", options=ours)),
        ("ollama", Setup("ollama-cache", "Today's engine with the cache for big models", "ollama", start_ollama(fit, True), big)),
        ("ollama", Setup("ollama-cache-pinned", "The same, with memory the card reads directly", "ollama", start_ollama(dict(fit, LLAMA_ARG_NO_HOST=None), True), big)),
        ("llama", Setup("llama-cache", "The newest llama.cpp with the cache", "openai", start_llama(["--moe-cache-fit", "--no-host", "--spec-type", "draft-mtp", "--spec-draft-n-max", "2"]))),
        ("llama", Setup("llama-cache-pinned", "The same, with memory the card reads directly", "openai", start_llama(["--moe-cache-fit", "-lm", "none", "--spec-type", "draft-mtp", "--spec-draft-n-max", "2"]))),
        ("strata", Setup("strata", "RustingStrata", "strata", start_strata(["--mtp", "2"]))),
    ]
    only = [x for x in args.only.split(",") if x]
    for group, s in plan:
        if only and group not in only:
            continue
        if group == "ollama" and s.key == "ollama-cache-pinned" and "LLAMA_ARG_NO_HOST" not in service_env:
            continue  # the same as the one before
        tried.append(s)
        attempt(s)
        cache_note(s)

    # Does guessing words ahead help each engine here, or not?
    for group, key, make in (("ollama", "ollama", None), ("llama", "llama", None), ("strata", "strata", None)):
        done = [s for s in tried if s.key.startswith(key) and s.write and not s.error]
        if not done:
            continue
        best = min(done, key=Setup.turn)
        if key == "ollama":
            s = Setup(best.key + "-noguess", best.name + ", without guessing ahead", "ollama", best.start, dict(best.options, draft_num_predict=0))
        elif key == "llama":
            flags = ["--moe-cache-fit"] + (["-lm", "none"] if best.key.endswith("pinned") else ["--no-host"])
            s = Setup(best.key + "-noguess", best.name + ", without guessing ahead", "openai", start_llama(flags))
        else:
            s = Setup("strata-noguess", "RustingStrata, without guessing ahead", "strata", start_strata(["--mtp", "0"]))
        tried.append(s)
        attempt(s)
        cache_note(s)

    # The answers: today's, and the quickest of each other engine if it is worth it.
    base = next((s for s in tried if s.key == "today" and s.write), None)
    finalists = [base] if base else []
    for key in ("ollama", "llama", "strata"):
        done = [s for s in tried if s.key.startswith(key) and s.write and not s.error]
        if done:
            best = min(done, key=Setup.turn)
            if args.quick or not base or base.turn() / best.turn() >= WORTH:
                finalists.append(best)
    say("\nNow the same questions to the quickest ones, to see if the answers are as good.")
    for s in finalists:
        attempt(s, True)

    text = show(True)
    say("\n" + "=" * 70 + "\nCopy everything between the lines and paste it to Claude:\n" + "=" * 70)
    say(text)
    say("=" * 70)
    if os.environ.get("WAYLAND_DISPLAY") and shutil.which("wl-copy"):
        subprocess.run(["wl-copy"], input=text.encode())
        say("It's already copied: just paste.")
    say(f"It is also in {RESULT}. Everything else was cleaned up.")


if __name__ == "__main__":
    tried, facts = [], ""
    try:
        main()
    except KeyboardInterrupt:
        say("\nStopped. Cleaning up...")
        if tried:
            say(f"What was measured so far is in {RESULT}.")
        sys.exit(130)
