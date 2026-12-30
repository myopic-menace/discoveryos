#!/usr/bin/env python3
"""Runs every topic of Forge's web guide in a real browser: each example is put
together into an app as Forge does it, and each of its tests runs on a freshly
opened page with nothing kept.

    python3 tools/try-web-guide.py [--pictures FOLDER] [topic ...]

Needs Chrome or Chromium (set CHROME to its path if it isn't found)."""
import concurrent.futures as cf, itertools, json, os, re, shutil, subprocess, sys, tempfile, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WEB = ROOT / "data/forge/web"
KIT = Path(os.environ.get("KIT", ROOT / "crates/discovery-core/assets/build"))
BLOCK = re.compile(r"^### (FILE: (\S+)|TESTS)\n```\w*\n(.*?)^```$", re.S | re.M)


def chrome():
    for c in (os.environ.get("CHROME"), "google-chrome", "chromium", "/opt/pw-browsers/chromium"):
        p = c and (shutil.which(c) or (c if os.path.isfile(c) else None))
        if p:
            return p
    sys.exit("Chrome isn't here: set CHROME to its path")


def read(topic):
    text = topic.read_text()
    head, body = re.match(r"---\n(.*?)\n---\n(.*)", text, re.S).groups()
    head = dict(l.split(": ", 1) for l in head.splitlines())
    files, tests = [], ""
    for m in BLOCK.finditer(body):
        if m[2]:
            files.append((m[2], m[3]))
        else:
            tests += m[3]
    return head, body, files, tests


def page(topic, which):
    """The topic's app as one page; which: a test's number, or None to only draw it."""
    head, _, files, tests = read(topic)
    safe = lambda s: s.replace("</script", "<\\/script")
    out = ['<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Example</title><style>', (WEB / "look.css").read_text()]
    out += [t for n, t in files if n.endswith(".css")]
    out.append("</style></head><body>")
    ready = [r.strip() for r in head.get("ready", "").split(",") if r.strip()]
    scripts = [(KIT / "kit.js").read_text()] + [(WEB / "ready" / r).read_text() for r in ready]
    scripts += [t for n, t in files if n.endswith(".js")] + ["start();", (KIT / "try.js").read_text(), tests]
    out += [f"<script>\n{safe(s)}\n</script>" for s in scripts]
    # The picture never comes until the result is in, so the browser waits for it.
    out.append("""<img src="/hold" alt="" hidden><script>(async () => {
      const w = %s, r = w === null ? TRY.names() : await TRY.run(w);
      await fetch('/done', { method: 'POST', body: r });
    })();</script></body></html>""" % json.dumps(which))
    return "".join(out)


class Pages(BaseHTTPRequestHandler):
    """Hands out one page per number and takes its result back."""
    jobs = {}

    def job(self):
        n = self.path.split("/")[1] if self.path.count("/") > 1 else self.headers.get("Referer", "").split("/")[3]
        return self.jobs[n]

    def answer(self, body=b"", kind="text/html; charset=utf-8"):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        try:
            if self.path == "/hold":
                self.job()["done"].wait(20)
                self.answer()
            else:
                self.answer(self.job()["page"].encode())
        except (KeyError, IndexError, BrokenPipeError, ConnectionError):
            pass

    def do_POST(self):
        j = self.job()
        j["result"] = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.answer()
        j["done"].set()

    def log_message(self, *_):
        pass


numbers = itertools.count()


def run(browser, topic, which, picture=None, size="412,860"):
    n, job = str(next(numbers)), {"page": page(topic, which), "done": threading.Event(), "result": None}
    Pages.jobs[n] = job
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as d:
        cmd = [browser, "--headless", "--no-sandbox", "--disable-gpu", "--hide-scrollbars", "--no-proxy-server", "--disable-background-networking", "--disable-component-update", "--autoplay-policy=no-user-gesture-required", "--force-prefers-reduced-motion", f"--user-data-dir={d}", f"--window-size={size}"]
        cmd += [f"--screenshot={picture}"] if picture else ["--dump-dom"]
        try:
            r = subprocess.run([*cmd, "--enable-logging=stderr", f"http://127.0.0.1:{Pages.port}/{n}/"], capture_output=True, text=True, timeout=40)
        except subprocess.TimeoutExpired:
            return None, ["the browser never finished"]
    del Pages.jobs[n]
    errors = [l.split('"', 1)[1] for l in r.stderr.splitlines() if "CONSOLE" in l and ("Uncaught" in l or "Error" in l)]
    return job["result"], errors


def main():
    args = sys.argv[1:]
    pictures = None
    if "--pictures" in args:
        i = args.index("--pictures")
        pictures = Path(args[i + 1]).resolve()
        pictures.mkdir(parents=True, exist_ok=True)
        del args[i : i + 2]
    browser, bad, count = chrome(), 0, 0
    server = ThreadingHTTPServer(("127.0.0.1", 0), Pages)
    server.daemon_threads = True
    Pages.port = server.server_port
    threading.Thread(target=server.serve_forever, daemon=True).start()
    topics = [t for t in sorted((WEB / "topics").glob("*.md")) if not args or t.stem in args]

    def one(t):
        _, _, files, _ = read(t)
        if not files:
            return t, []
        names, errors = run(browser, t, None)
        if names is None or errors:
            return t, [("opens", errors or ["it did not start"])]
        res = []
        for i, n in enumerate(names):
            r, errors = run(browser, t, i, pictures and pictures / f"{t.stem}-{i}.png")
            res.append((n, [r[1]] if r else [] if r == [] else errors or ["it did not finish"]))
        if pictures:
            run(browser, t, len(names) - 1, pictures / f"{t.stem}-wide.png", "1100,760")
        return t, res or [("tests", ["it has none"])]

    with cf.ThreadPoolExecutor(os.cpu_count() or 2) as pool:
        for t, res in pool.map(one, topics):
            size = len(read(t)[1])
            print(f"{t.stem} ({size} characters)")
            if size > 6000:
                res.append(("size", ["more than 6,000 characters: Forge would never send it"]))
            for n, wrong in res:
                count += 1
                bad += bool(wrong)
                print("  " + ("no  " if wrong else "ok  ") + n + "".join("\n        " + w for w in wrong))
    print(f"{count - bad} of {count} work")
    sys.exit(bool(bad))


main()
