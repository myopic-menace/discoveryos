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


def look(item):
    url, sha, size = item
    r = subprocess.run(["curl", "-sIL", "--retry", "3", "--retry-delay", "5", "--retry-all-errors", "--connect-timeout", "30", "--max-time", "120", url], capture_output=True, text=True)
    h = {}
    for line in r.stdout.splitlines():
        k, _, v = line.partition(":")
        # The first of these is the file's own; the length is the last answer's.
        if k.lower() == "content-length":
            h["content-length"] = v.strip()
        else:
            h.setdefault(k.lower(), v.strip())
    codes = re.findall(r"^HTTP/\S+ (\d+)", r.stdout, re.M)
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
