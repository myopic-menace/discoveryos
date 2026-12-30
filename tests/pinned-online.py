#!/usr/bin/env python3
"""Asks the real download places whether the big files Local AI and Dictation
fetch by name, size and checksum are still the same files.

On 24 December 2026 the maker of the speech model replaced its archive on
GitHub under the same name. Every new download of the voice was then thrown
away as damaged, and nothing here noticed. Run by tests/catalog-online.sh.
"""
import concurrent.futures
import json
import re
import subprocess
import sys
import threading
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "crates/discovery-core/src"
HF = "https://huggingface.co/"


def wanted():
    """(address, checksum, size) of every file the source pins."""
    t = (SRC / "localai_addons.rs").read_text()
    words = dict(re.findall(r'const (\w+): &str = "([^"]*)";', t))
    sizes = {k: int(v.replace("_", "")) for k, v in re.findall(r"const (\w+): u64 = ([0-9_]+);", t)}
    number = lambda x: sizes[x] if x in sizes else int(x.replace("_", ""))
    word = lambda x: words[x] if x in words else x.strip('"')
    out = [(HF + f, s, number(n)) for f, s, n in re.findall(r'\bhf\(\s*"([^"]+)",\s*"([0-9a-f]{64})",\s*([\w]+)\s*\)', t)]
    at = re.search(r'const AT: &str = "([^"]+)"', t).group(1)
    out += [(f"{HF}{at}/{f}", s, number(n)) for f, s, n in re.findall(r'\bear\("([^"]+)", "[^"]+", "([0-9a-f]{64})", ([\w]+)\)', t)]
    gh = re.search(r'let gh = "([^"]+)"', t).group(1)
    for u, s, n in re.findall(r'Part \{ url: format!\("(\{gh\}[^"]+)"\), sha256: "([0-9a-f]{64})", bytes: ([\w]+)', t):
        out.append((re.sub(r"\{(\w+)\}", lambda m: gh if m[1] == "gh" else words[m[1]], u), s, number(n)))
    out.append((words["SD"], words["SD_SHA256"], sizes["SD_BYTES"]))
    out.append((words["SIMPLEX"], words["SIMPLEX_SHA256"], sizes["SIMPLEX_BYTES"]))
    # Everything pinned was read above; a new way of writing one is not passed over.
    pinned = set(re.findall(r'"([0-9a-f]{64})"', t)) - {s for _, s, _ in out}
    if pinned:
        sys.exit(f"  {len(pinned)} checksums in localai_addons.rs are not understood by tests/pinned-online.py: {sorted(pinned)[0]}")
    # Forge's offline Rust kit: each list has its own address.
    k = (SRC / "localai_kit.rs").read_text()
    at = dict(re.findall(r'const (\w+): &str = "(https://[^"]+)";', k))
    for lst, base in (("RUST", "RUST_DAY"), ("ARCH_PARTS", "ARCH")):
        body = re.search(r"const %s: \[.*?\] = \[(.*?)\n\];" % lst, k, re.S).group(1)
        out += [(f"{at[base]}/{f}", s, number(n)) for f, s, n in re.findall(r'\("([^"]+)", "([0-9a-f]{64})", ([0-9_]+)\)', body)]
    v = re.search(r'const KIT: &str = "(\d+)";', k).group(1)
    ours = re.search(r'const OURS_SHA256: &str = "([0-9a-f]{64})";\s*const OURS_BYTES: u64 = ([0-9_]+);', k)
    out.append((f"https://github.com/myopic-menace/discoveryos/releases/download/rust-kit-{v}/discovery-rust-kit-{v}.tar.zst", ours[1], number(ours[2])))
    pinned = set(re.findall(r'"([0-9a-f]{64})"', k)) - {s for _, s, _ in out}
    if pinned:
        sys.exit(f"  {len(pinned)} checksums in localai_kit.rs are not understood by tests/pinned-online.py")
    # And its Android kit.
    k = (SRC / "localai_kit_android.rs").read_text()
    central = re.search(r'const CENTRAL: &str = "([^"]+)";', k).group(1)
    kit = [(u if u.startswith("https://") else f"{central}/{u}", s, number(n)) for u, s, n in re.findall(r'"([^"\s]+/[^"\s]+)",\s*(?:"[^"\s]+",\s*)?"([0-9a-f]{64})",\s*([0-9_]+)', k)]
    if set(re.findall(r'"([0-9a-f]{64})"', k)) - {s for _, s, _ in kit}:
        sys.exit("  some checksums in localai_kit_android.rs are not understood by tests/pinned-online.py")
    out += kit
    h = (SRC / "handy.rs").read_text()
    for r, body in re.findall(r'\n    repo: "([^"]+)",(.*?)\n\};', h, re.S):
        one = dict(re.findall(r'(\w+): "?([^",]+)"?,', body))
        out.append((f"{HF}{r}/resolve/{one['revision']}/{one['file']}", one["sha256"], number(one["bytes"])))
    for p in ROOT.rglob("local-ai-models.json"):
        if "target" in p.parts:
            continue
        def walk(o):
            if isinstance(o, dict):
                i = o.get("import")
                if isinstance(i, dict):
                    for f in i.get("files", []):
                        name = f.get("file") or f.get("name") or f.get("path")
                        out.append((f"{HF}{i['repo']}/resolve/{i.get('revision', 'main')}/{name}", f["sha256"], f.get("bytes") or f.get("size")))
                for v in o.values():
                    walk(v)
            elif isinstance(o, list):
                for v in o:
                    walk(v)
        walk(json.loads(p.read_text()))
    return sorted(set(out))


CENTRAL = "https://repo1.maven.org/maven2/"
MIRROR = "https://maven-central.storage-download.googleapis.com/maven2/"
silent = {}  # place: how many of its files got no answer at all
lock = threading.Lock()


def ask(url):
    """The headers, or none. A place that says nothing is given a minute and a
    half for a file: with four tries of two minutes each, one silent place
    used up the whole check's 20 minutes, and nothing said which it was."""
    return subprocess.run(["curl", "-sIL", "--retry", "3", "--retry-delay", "5", "--retry-all-errors", "--retry-max-time", "60", "--connect-timeout", "15", "--max-time", "30", url], capture_output=True, text=True).stdout


def look(item):
    url, sha, size = item
    place = url.split("/")[2]
    with lock:
        if silent.get(place, 0) >= 2:
            return f"{url} wasn't asked for: {place} doesn't answer"
    said = ask(url)
    # Maven's own place turns away whoever asks for much at once; Local AI
    # then takes the same file from Google's copy (mirror() in localai_addons.rs).
    if url.startswith(CENTRAL) and re.findall(r"^HTTP/\S+ (\d+)", said, re.M)[-1:] != ["200"]:
        said = ask(MIRROR + url[len(CENTRAL):])
    if not re.search(r"^HTTP/\S+ \d+", said, re.M):
        with lock:
            silent[place] = silent.get(place, 0) + 1
    h = {}
    for line in said.splitlines():
        k, _, v = line.partition(":")
        # The first of these is the file's own; the length is the last answer's.
        if k.lower() == "content-length":
            h["content-length"] = v.strip()
        else:
            h.setdefault(k.lower(), v.strip())
    codes = re.findall(r"^HTTP/\S+ (\d+)", said, re.M)
    if not codes or codes[-1] != "200":
        return f"{url} can't be fetched ({codes[-1] if codes else 'no answer'})"
    got = h.get("x-linked-size") or h.get("content-length")
    if got and int(got) != size:
        return f"{url} is another file now: {got} bytes, {size} wanted"
    tag = h.get("x-linked-etag", "").strip('W/"')
    if re.fullmatch(r"[0-9a-f]{64}", tag) and tag != sha:
        return f"{url} is another file now (its checksum changed)"
    if "-v" in sys.argv:
        print("  ", h.get("x-repo-commit", "-"), url)
    return None


files = wanted()
with concurrent.futures.ThreadPoolExecutor(6) as pool:
    bad = [b for b in pool.map(look, files) if b]
for b in bad:
    print(f"  MISSING: {b}")
print(f"  {len(files)} files asked, {len(bad)} changed or gone")
sys.exit(1 if bad else 0)
