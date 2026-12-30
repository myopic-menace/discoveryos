#!/usr/bin/env python3
"""Packs Forge's three guides (data/forge) into the files Local AI downloads.

    python3 tools/pack-forge-guides.py OUT          makes forge-guide-{web,cosmic,android}.tar
    python3 tools/pack-forge-guides.py OUT --check  and compares them with localai_guides.rs

The same files always make the very same archive. In it:
    basics.md errors.md   for every question, and for what went wrong
    topics/NAME.md        one topic: head (title, when) and text
    files/NAME/...        ready files of a topic, to copy into the app
    files/look/...        the same for every app"""
import base64, hashlib, io, re, sys, tarfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FORGE = ROOT / "data/forge"
MOST = 6000


def head(text):
    h, body = re.match(r"---\n(.*?)\n---\n(.*)", text, re.S).groups()
    return dict(l.split(": ", 1) for l in h.splitlines()), body.strip() + "\n"


USUAL = re.compile(r"import (android\.(app|os|widget|view|content|graphics)\.\w+|java\.util\.\w+|java\.io\.\w+);")
KNOWN = ("use cosmic::app::Task;", "use cosmic::{Element, theme};", "use serde::", "use cosmic::iced::{Alignment, Length, Subscription};", "use cosmic::iced::{Length, Subscription};", "use cosmic::widget::")


def uses(kind, text):
    """The imports a model wouldn't guess, in front of the parts."""
    if kind == "java":
        l = [i for i in re.findall(r"^import .*;$", text, re.M) if not USUAL.fullmatch(i)]
        packs = [i.rsplit(".", 1)[0] for i in l]
        l = list(dict.fromkeys(f"{k}.*;" if packs.count(k) > 2 else i for i, k in zip(l, packs)))
    else:
        l = [i for i in re.findall(r"^(?:mod \w+;|use .*;)$", text, re.M) if not i.startswith(KNOWN)]
    return "\n".join(l) + "\n\n" if l else ""


def filled(body, folder):
    """{{file}} becomes the marked parts of that file, or all of it."""

    def put(m):
        text = (folder / m[1]).read_text()
        if m[1] == "Cargo.add":
            return text if "\n" in text.strip() else text.strip()
        parts = re.findall(r"^ *// <part>\n(.*?)^ *// </part>\n?", text, re.S | re.M)
        # Without the comment about the file and the imports, unless it is marked whole.
        kind = {".rs": "rust", ".java": "java", ".xml": "xml"}.get(Path(m[1]).suffix, "")
        body = "\n// ...\n\n".join(p.strip("\n") + "\n" for p in parts) if parts else text
        if parts:
            body = uses(kind, text) + body
        name = m[1] if kind == "java" else ""
        return (f"`{name}`\n\n" if name else "") + f"```{kind}\n{body}```"

    return re.sub(r"\{\{(.+?)\}\}", put, body)


def guide(name):
    g, out = FORGE / name, {}
    for f in ("basics.md", "errors.md"):
        out[f] = (g / f).read_bytes()
    topics = sorted((g / "topics").glob("*.md")) if name == "web" else sorted(g.glob("*/topic.md"))
    for t in topics:
        n = t.stem if name == "web" else t.parent.name
        h, body = head(t.read_text())
        body = filled(body, t.parent)
        if len(body) > MOST:
            sys.exit(f"{name}/{n} has {len(body)} characters, {MOST} is the most Forge can send")
        out[f"topics/{n}.md"] = f"---\ntitle: {h['title']}\nwhen: {h['when']}\n---\n{body}".encode()
        for r in filter(None, h.get("ready", "").replace(",", " ").split()):
            out[f"files/{n}/{r}"] = ((g / "ready" if name == "web" else t.parent) / r).read_bytes()
    if name == "web":
        fonts = "".join(f"@font-face{{font-family:Jost;font-weight:{w};font-display:swap;src:url(data:font/woff2;base64,{base64.b64encode((g / f'jost-{w}.woff2').read_bytes()).decode()}) format('woff2')}}\n" for w in (300, 400, 500))
        out["files/look/look.css"] = fonts.encode() + (g / "look.css").read_bytes()
        out["OFL-Jost.txt"] = (g / "OFL-Jost.txt").read_bytes()
    if name == "android":
        for f in sorted(p for p in (g / "look").rglob("*") if p.is_file()):
            r = f.relative_to(g / "look").as_posix()
            out[r if r.startswith("OFL") else f"files/look/{r}"] = f.read_bytes()
    return out


def tar(files):
    b = io.BytesIO()
    with tarfile.open(fileobj=b, mode="w", format=tarfile.USTAR_FORMAT) as t:
        for n in sorted(files):
            i = tarfile.TarInfo(n)
            i.size, i.mode, i.mtime = len(files[n]), 0o644, 0
            t.addfile(i, io.BytesIO(files[n]))
    return b.getvalue()


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    rust = (ROOT / "crates/discovery-core/src/localai_guides.rs").read_text() if "--check" in sys.argv else None
    bad = False
    for name in ("web", "cosmic", "android"):
        t = tar(guide(name))
        (out / f"forge-guide-{name}.tar").write_bytes(t)
        sha = hashlib.sha256(t).hexdigest()
        print(f"{name:8} {len(t):>8} bytes  {sha}")
        if rust is not None and (sha not in rust or f"{len(t):_}" not in rust):
            bad = True
            print(f"  localai_guides.rs has another one: raise data/forge/VERSION and put these in")
    sys.exit(bad)


main()
