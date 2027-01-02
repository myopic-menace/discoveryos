#!/usr/bin/env python3
"""Which virtual computers a change to tests/vm is about.

    python3 tests/vm/pick.py BASE        what changed since the commit BASE

Prints the scenarios whose own lines changed, then those that use something
that did, at most eight. A change to what every one of them uses gives a small
round. The full round is started by hand and runs on Sundays.
"""
import ast
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
SMALL = ["install", "upgrade", "everyday"]
MOST = 8
# These start from a release of their own, named behind them.
FROM = {"old": "old-5.144", "released": "released-5.121", "newcomer-update": "newcomer-update-5.144"}


def pieces(text):
    """(name, first line, last line) of every function, class method and value."""
    def of(body):
        for n in body:
            first = min([n.lineno, *(d.lineno for d in getattr(n, "decorator_list", []))])
            if isinstance(n, ast.ClassDef):
                yield from of(n.body)
            elif isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef)):
                yield n.name, first, n.end_lineno
            elif isinstance(n, ast.Assign):
                for t in n.targets:
                    if isinstance(t, ast.Name):
                        yield t.id, first, n.end_lineno
    return list(of(ast.parse(text).body))


def changed(base):
    names = set()
    out = subprocess.run(["git", "diff", "--no-color", "-U0", base, "--", "tests/vm/*.py"], check=True, capture_output=True, text=True, cwd=f"{HERE}/../..").stdout
    here = []
    for line in out.splitlines():
        if line.startswith("+++ "):
            f = f"{HERE}/../../{line[6:]}"
            here = pieces(open(f).read()) if line.startswith("+++ b/") and os.path.exists(f) else []
        m = re.match(r"@@ -\S+ \+(\d+)(?:,(\d+))? @@", line)
        if m:
            first = int(m[1])
            last = first + max(int(m[2] or 1), 1) - 1
            names |= {n for n, a, b in here if a <= last and b >= first}
    return names - {"SCENARIOS", "main", "serve"}


def uses():
    """name: the names in it, over all the files (by name alone, so rather too much than too little)."""
    found = {}
    for f in os.listdir(HERE):
        if f.endswith(".py") and f != "pick.py":
            text = open(f"{HERE}/{f}").read()
            lines = text.splitlines()
            for name, a, b in pieces(text):
                found.setdefault(name, set()).update(re.findall(r"[A-Za-z_]\w*", "\n".join(lines[a - 1:b])))
    return {n: {w for w in words if w in found and w != n} for n, words in found.items()}


def scenarios():
    import comeback
    import first_day
    import run
    import stress
    import week
    return {**run.SCENARIOS, **stress.SCENARIOS, **comeback.SCENARIOS, **week.SCENARIOS, **first_day.SCENARIOS}


def pick(names, everyone, use):
    own = [s for s, f in everyone.items() if f.__qualname__.split(".")[0] in names]
    def reaches(f):
        seen, todo = set(), [f.__qualname__.split(".")[0]]
        while todo:
            n = todo.pop()
            if n not in seen:
                seen.add(n)
                todo += use.get(n, ())
        return seen & names
    also = [s for s, f in everyone.items() if s not in own and reaches(f)]
    if len(own) + len(also) > MOST:
        also = [s for s in SMALL if s not in own]
    return (own + also)[:MOST]


if __name__ == "__main__":
    print(" ".join(FROM.get(s, s) for s in pick(changed(sys.argv[1]), scenarios(), uses())))
