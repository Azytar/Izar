#!/usr/bin/env python3
"""Checks reports/quasar/evidence.jsonl for internal consistency.

Fails on: missing required fields, a sha256 that is not 64 hex digits, a
commit that git cannot resolve, a raw-artifact path that does not exist, a
gate or row referencing an unknown evidence id, and any TODO placeholder.
Run from the repository root: python3 tools/quasar-evidence-check.py
"""
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REGISTRY = ROOT / "reports/quasar/evidence.jsonl"
ACCEPTANCE = ROOT / "reports/quasar/acceptance.json"
REQUIRED = [
    "id", "claim", "value", "commit", "environment", "workload", "boundary",
    "units", "samples", "raw", "reproduce", "host", "limits",
]

problems = []
seen = set()
for number, line in enumerate(REGISTRY.read_text().splitlines(), 1):
    if not line.strip():
        continue
    try:
        row = json.loads(line)
    except json.JSONDecodeError as error:
        problems.append(f"line {number}: invalid JSON: {error}")
        continue
    missing = [key for key in REQUIRED if key not in row]
    if missing:
        problems.append(f"line {number}: missing {missing}")
    if row.get("id") in seen:
        problems.append(f"line {number}: duplicate id {row.get('id')}")
    seen.add(row.get("id"))
    if "TODO" in line:
        problems.append(f"line {number}: placeholder TODO")
    if row.get("commit"):
        commit = row["commit"].split()[0]
        if subprocess.run(
            ["git", "cat-file", "-e", f"{commit}^{{commit}}"], cwd=ROOT,
            capture_output=True,
        ).returncode != 0:
            problems.append(f"line {number}: unknown commit {commit}")
    value = row.get("value")
    if isinstance(value, str) and len(value) == 64 and all(c in "0123456789abcdef" for c in value):
        pass  # a sha256 is well formed
    elif isinstance(value, str) and "sha256" in row.get("units", ""):
        problems.append(f"line {number}: malformed sha256 {value!r}")
    raw = row.get("raw")
    if raw and not (ROOT / raw).exists():
        problems.append(f"line {number}: raw artifact {raw} does not exist")

if ACCEPTANCE.exists():
    acceptance = json.loads(ACCEPTANCE.read_text())
    for gate, entry in acceptance.get("gates", {}).items():
        for evidence in entry.get("evidence", []):
            if evidence not in seen:
                problems.append(f"gate {gate}: unknown evidence {evidence}")

for problem in problems:
    print(problem)
print(f"{len(seen)} evidence rows, {len(problems)} problem(s)")
sys.exit(1 if problems else 0)
