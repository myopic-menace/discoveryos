"""The embedded verifier must not reverse a signed expected result."""
import json
from pathlib import Path
import subprocess
import sys

verifier = Path(__file__).resolve().parents[1] / "crates/discovery-core/src/localai_check.py"
cases = [
    ("expected: -5", -5, None),
    ("returns -5", 5, "-5"),
    ("output: -0.5", -0.5, None),
    ("output: -0.5", 0.5, "-0.5"),
    ("-> -5", -5, None),
    ("result -> -5", 5, "-5"),
    ("result → -5", -5, None),
    ("-5", -5, None),
    ("-5", 5, "-5"),
    ("expected: 5", 5, None),
    ("outputs => 5", -5, "5"),
    ("output - 5", 5, None),
    ("- 5", 5, None),
    ("a descriptive remark", -5, None),
]
for comment, actual, wrong in cases:
    job = {"code": f"def f(): return {actual}\nprint(f()) # {comment}"}
    proc = subprocess.run([sys.executable, str(verifier)], input=json.dumps(job),
                          text=True, capture_output=True, check=True, timeout=10)
    result = json.loads(proc.stdout)
    assert result["state"] == "fine", (comment, actual, result)
    expected = [] if wrong is None else [{"call": "f()", "said": wrong, "got": repr(actual)}]
    assert result["off"] == expected, (comment, actual, result)
print(f"{len(cases)} signed expected-value checks passed")
