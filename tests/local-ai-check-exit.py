#!/usr/bin/env python3
"""Test the actual verifier with harmless snippets, no model or sandbox needed."""
import json
import pathlib
import subprocess
import sys

script = pathlib.Path(__file__).resolve().parents[1] / "crates/discovery-core/src/localai_check.py"


def check(code, expected, reason=""):
    result = subprocess.run(
        [sys.executable, "-I", str(script)],
        input=json.dumps({"code": code}),
        text=True, capture_output=True, check=True, timeout=10,
    )
    report = json.loads(result.stdout)
    assert report["state"] == expected, report
    assert reason in report["why"], report
    return report


check("import sys\nprint('invalid')\nsys.exit(1)", "cannot", "status 1")
check("import sys\nsys.exit('failed to read input')", "cannot", "failed to read input")
check("import argparse\np=argparse.ArgumentParser()\np.add_argument('file')\np.parse_args([])", "cannot", "status 2")
check("import sys\nsys.exit(0.0)", "cannot", "nonzero")
assert check("import sys\nprint('good')\nsys.exit(0)", "fine")["printed"] == "good\n"
check("import sys\nsys.exit()", "fine")
check("print(42)", "fine")
check("raise ValueError('oops')", "wrong", "ValueError")
print("Local AI exit-status checks passed.")
