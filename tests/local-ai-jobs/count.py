#!/usr/bin/env python3
"""Adds up what crates/discovery-core/src/localai_jobs.rs wrote down.

count.py jobs.jsonl             a table for each round (label, model, effort)
count.py jobs.jsonl --bad LABEL what went wrong in one round
"""
import json
import sys
from collections import defaultdict

rows = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
rounds = defaultdict(list)
for r in rows:
    rounds[(r["label"], r["model"], r["effort"])].append(r)


def share(n, all_):
    return f"{n}/{all_} ({100 * n / max(all_, 1):.0f}%)"


def has(r, start):
    return any(w.startswith(start) for w in r["wrong"])


if "--bad" in sys.argv:
    label = sys.argv[sys.argv.index("--bad") + 1]
    for r in rows:
        if r["label"] == label and not r["ok"]:
            print(f"\n## {r['job']} #{r['run']} ({r['model']}, {r['secs']:.0f} s): {r['wrong']}")
            for c in r["calls"]:
                print(f"   {c['tool']} {c['args'][:220]}{' -> ERROR ' + str(c['error'])[:200] if c['error'] else ''}")
            print("   >", r["text"][:700].replace("\n", "\n   > "))
    sys.exit()

for (label, model, effort), rs in rounds.items():
    calls = [c for r in rs for c in r["calls"]]
    print(f"\n{label or '-'} | {model} | effort {effort} | {len(rs)} runs, {sum(r['secs'] for r in rs) / len(rs):.0f} s each")
    print("  done right:         ", share(sum(r["ok"] for r in rs), len(rs)))
    print("  claimed, not done:  ", sum(has(r, "claimed") for r in rs))
    print("  went round in loops:", sum("over and over" in r["error"] or "kept asking" in r["error"] or "repeating" in r["error"] for r in rs))
    print("  stopped early:      ", sum(bool(r["error"]) or r["cut"] or not r["text"].strip() for r in rs))
    print("  tool calls refused: ", share(sum(bool(c["error"]) for c in calls), len(calls)))
    by = defaultdict(list)
    for r in rs:
        by[r["job"]].append(r["ok"])
    bad = {j: f"{sum(o)}/{len(o)}" for j, o in by.items() if not all(o)}
    print("  not always right:   ", ", ".join(f"{j} {n}" for j, n in bad.items()) or "none")
