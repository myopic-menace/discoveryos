#!/usr/bin/env python3
"""The guide, the messages and the screens use the same words.

Checks, without building anything:
- every link inside the guide leads somewhere;
- every `discovery ...` command in the guide is one the program knows;
- every "Ground Control > page > line" named in the guide, in a message or in
  a script of the image is on a screen, and its page is in the side bar;
- every "Settings > page" of Local AI is one of its tabs;
- names that were given up (see GONE) are not back.
"""
import html
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
faults = []


def words(t):
    """Text of a page or a Rust string, with one kind of arrow."""
    t = re.sub(r"\\u\{([0-9a-f]+)\}", lambda m: chr(int(m.group(1), 16)), t)
    return t.replace("\u2019", "'").replace("\u2026", "...").replace("\\n# ", " ").replace("\\n", " ").replace('\\"', '"')


def literals(folder):
    out = set()
    for f in sorted((ROOT / folder).rglob("*.rs")):
        for m in re.finditer(r'"((?:[^"\\]|\\.)*)"', f.read_text()):
            s = words(m.group(1)).strip()
            if 1 < len(s) < 60:
                out.add(s.removesuffix("..."))
    return out


def source(path):
    return (ROOT / path).read_text()


# ---- the guide as text
page = source("data/guide.html")
page = re.sub(r"<style.*?</style>", "", page, flags=re.S)
ids = set(re.findall(r'id="([^"]+)"', page))
for a in sorted(set(re.findall(r'href="#([^"]+)"', page)) - ids):
    faults.append(f"guide: the link to #{a} leads nowhere")
code = [html.unescape(re.sub("<[^>]+>", "", c)) for c in re.findall(r"<code[^>]*>(.*?)</code>", page, flags=re.S)]
guide = words(re.sub(r"\s+", " ", html.unescape(re.sub("<[^>]+>", "", re.sub("</(p|li|td|th|h[1-6]|pre)>", " \u00b6 ", page)))))

# ---- commands
main = source("crates/discovery/src/main.rs")
known = set(re.findall(r'"([a-z-]+)"', main.split("const COMMANDS: &[&str] = &[", 1)[1].split("];", 1)[0]))
known |= set(re.findall(r'"([a-z-]+)" (?:\| "[a-z-]+" )*=>', main)) | set(re.findall(r'\| "([a-z-]+)"', main))
every = set(re.findall(r'"([a-z-]+)"', main)) | literals("crates/discovery-core/src")
for c in code:
    for line in c.split("\n"):
        for m in re.finditer(r"(?:^|sudo |\| |&& |; )discovery ([a-z][a-z-]*)((?: -{0,2}[a-z][a-z-]*)*)", line.split("#")[0]):
            if m.group(1) not in known:
                faults.append(f"guide: there is no command 'discovery {m.group(1)}'")
            for o in re.findall(r"--[a-z-]+", m.group(2)):
                if f'"{o}"' not in main:
                    faults.append(f"guide: 'discovery {m.group(1)}' has no option {o}")

# ---- places on the screens
gc = literals("crates/ground-control/src") | literals("crates/discovery-core/src/health.rs")
nav = re.findall(r'\(Page::\w+, "([^"]+)"', source("crates/ground-control/src/app.rs").split("const NAV", 1)[1].split("];", 1)[0])
tabs = re.findall(r'"([^"]+)"', source("crates/local-ai/src/app.rs").split("const TABS", 1)[1].split("];", 1)[0])
tabs = [t for t in tabs if not t.endswith("-symbolic")]
assert len(nav) == 9 and len(tabs) >= 10, (nav, tabs)
# Pages of COSMIC Settings, Steam, Firefox and Handy that the guide names.
OTHERS = ["Accessibility", "Advanced", "Appearance", "Bluetooth", "Certificates", "Controller", "Desktop", "Displays", "Downloads", "Input Devices", "Interface",
          "Keyboard", "Network", "Privacy & Security", "Sound", "Storage", "Users", "Wallpaper"]


def longest(text, names):
    """The longest of `names` that `text` begins with, as whole words."""
    got = [n for n in names if text.startswith(n) and not text[len(n):len(n) + 1].isalnum()]
    return max(got, key=len, default=None)


def places(where, text):
    for m in re.finditer(r"Ground Control \u203a ", text):
        rest = text[m.end():]
        name = longest(rest, nav)
        if not name:
            faults.append(f"{where}: Ground Control has no page for '{rest[:40]}'")
            continue
        rest = rest[len(name):]
        while rest.startswith(" \u203a "):
            rest = rest[3:]
            n = longest(rest, gc)
            if not n:
                faults.append(f"{where}: nothing in Ground Control is called '{rest[:40]}' (after {name})")
                break
            name, rest = n, rest[len(n):].removeprefix("...")
    for m in re.finditer(r"(?<!\u203a )(?<!COSMIC )(?<!own )Settings \u203a ", text):
        rest = text[m.end():]
        if not longest(rest, tabs + OTHERS + sorted(gc)):
            faults.append(f"{where}: no Settings page for '{rest[:40]}'")


places("guide", guide)
GONE = ["Ground Control \u203a Change your apps", "Apps and use cases", "App Store app"]
for g in GONE:
    if g in guide:
        faults.append(f"guide: '{g}' is called something else now")
for f in sorted((ROOT / "crates").rglob("*.rs")):
    if "localai_jobs" in str(f):
        continue
    name = f.relative_to(ROOT)
    for n, line in enumerate(f.read_text().split("\n"), 1):
        if line.lstrip().startswith("//"):
            continue
        for m in re.finditer(r'"((?:[^"\\]|\\.)*)"', line):
            s = re.sub(r" +", " ", words(m.group(1)))
            places(f"{name}:{n}", s)
            for g in GONE:
                if g in s and s != g:
                    faults.append(f"{name}:{n}: '{g}' is called something else now")
for f in sorted((ROOT / "iso/airootfs/usr/lib/discovery/bin").iterdir()):
    try:
        places(f"{f.relative_to(ROOT)}", words(f.read_text()))
    except UnicodeDecodeError:
        pass

if faults:
    print("\n".join("  " + x for x in dict.fromkeys(faults)))
    sys.exit(f"{len(set(faults))} faults: put the words right, or the screen's name in the guide")
print(f"  ok: {len(code)} commands and names, {guide.count('Ground Control \u203a')} places in Ground Control")
