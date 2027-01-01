#!/usr/bin/env python3
"""Test the verifier's real output envelope with synthetic programs only."""
import json
import pathlib
import subprocess
import sys

script = pathlib.Path(__file__).resolve().parents[1] / "crates/discovery-core/src/localai_check.py"


def run(code):
    result = subprocess.run(
        [sys.executable, "-I", str(script)],
        input=json.dumps({"code": code}).encode(),
        check=True, capture_output=True, timeout=10,
    )
    # localai_tools.rs keeps at most 200,000 stdout bytes from the box.
    report = json.loads(result.stdout[:200_000])
    assert len(result.stdout) < 200_000, len(result.stdout)
    return report


# A single big print used to bypass the advertised capture limit.
for code in [
    "print('x' * 250000)",
    "print('😀' * 30000)",
    "import sys\nsys.stdout.buffer.write(b'x' * 250000)",
    "import sys\nfrom array import array\nsys.stdout.buffer.write(memoryview(array('I', [65] * 10000)))",
    "for _ in range(500):\n    print('x' * 100)",
]:
    result = run(code)
    assert result["state"] == "cannot", result["state"]
    assert "too much output" in result["why"], result["why"]
    assert len(result["printed"]) <= 12000, len(result["printed"])

# Captured output still works normally; specific exceptions are not hidden.
assert run("print('small 😀')")["printed"] == "small 😀\n"
assert run("import sys\nsys.stdout.buffer.write(b'hi')")["printed"] == "hi"
result = run("print('x' * 250000)\nraise ValueError('real error')")
assert result["state"] == "wrong" and "real error" in result["why"]
print("Local AI bounded checker output checks passed.")
