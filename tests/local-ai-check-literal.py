"""Only independently check prose claims with literal function arguments."""
import json
from pathlib import Path
import subprocess
import sys

verifier = Path(__file__).resolve().parents[1] / "crates/discovery-core/src/localai_check.py"
code = "def label(value): return len(value)"
cases = [
    ("label('a)b') returns 2", "3"),
    ("label('a)b') returns 3", None),
    ("label('a(b') returns 2", "3"),
    ("label('a(b') returns 3", None),
    ('label("a\\\"b)c") returns 1', "5"),
    ("label(value='abc') returns 2", "3"),
    ("label(value='a)b') returns 2", "3"),
    ("label(value='abc') returns 3", None),
    ("label({'a': (1, 2), 'b': 3}) returns 1", "2"),
    ("label(value=some_variable) returns 3", None),
    ("label(value=str(123)) returns 2", None),
    ("label(*['abc']) returns 2", None),
    ("label(**{'value': 'abc'}) returns 2", None),
    ("label(value='abc', value='xyz') returns 2", None),
]
for claim, expected in cases:
    proc = subprocess.run([sys.executable, str(verifier)],
                          input=json.dumps({"code": code, "says": [claim]}),
                          text=True, capture_output=True, check=True, timeout=10)
    result = json.loads(proc.stdout)
    assert result["state"] == "fine", (claim, result)
    assert [r["got"] for r in result["off"]] == ([] if expected is None else [expected]), (claim, result)
print(f"{len(cases)} literal-call checks passed")
