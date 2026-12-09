#!/usr/bin/env python3
"""Makes the public copy of the owner's guide.

The owner's own guide is personal. The copy that ships in the ISO and on
GitHub must not be, so this applies a private rules file (kept with the
private guide, never in this repository) and refuses to write the result if
anything the rules' guard pattern matches is still there:

    python3 tools/make-public-guide.py PRIVATE.md RULES.json PUBLIC.md

RULES.json holds: sections (heading line -> replacement text up to the next
heading of the same level or higher), drop (line patterns), replace (exact
[old, new] pairs, in order), global ([pattern, new] pairs), guard and
guard_case_sensitive (patterns that must not match afterwards; a match of the
first that is only a short word counts when the second matches too).
"""
import json
import re
import sys


def main(src, rules_path, dst):
    rules = json.load(open(rules_path, encoding="utf-8"))
    sections = rules.get("sections", {})
    lines = open(src, encoding="utf-8").read().split("\n")

    out, skip_level = [], None
    for line in lines:
        m = re.match(r"^(#+) ", line)
        if skip_level is not None:
            if m and len(m.group(1)) <= skip_level:
                skip_level = None
            else:
                continue
        if line.strip() in sections:
            out.extend(sections[line.strip()].rstrip("\n").split("\n"))
            out.append("")
            skip_level = len(m.group(1))
            continue
        out.append(line)
    drop = [re.compile(p) for p in rules.get("drop", [])]
    text = "\n".join(l for l in out if not any(p.search(l) for p in drop))

    missing = []
    for old, new in rules.get("replace", []):
        if old not in text:
            missing.append(old)
        text = text.replace(old, new)
    for pat, new in rules.get("global", []):
        text = re.sub(pat, new, text)

    guard = re.compile(rules["guard"], re.I)
    strict = re.compile(rules.get("guard_case_sensitive", r"(?!)"))
    left = []
    for n, line in enumerate(text.split("\n"), 1):
        hit = guard.search(line)
        if hit and (len(hit.group(0)) > 4 or strict.search(line)):
            left.append(f"  {n}: {line[:160]}")
    for old in missing:
        print(f"note: a rule no longer matches (guide changed?): {old[:90]}", file=sys.stderr)
    if left:
        print("Personal details are still in the public guide; add rules to the rules file:", file=sys.stderr)
        print("\n".join(left), file=sys.stderr)
        sys.exit(1)
    open(dst, "w", encoding="utf-8").write(text)


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
