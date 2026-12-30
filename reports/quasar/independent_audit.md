# QUASAR independent audit

Date: 2026-12-04. Status: **NOT COMPLETED**. Q-G52 is PARTIAL.

## What was attempted

A separate agent (not the implementation agent) was given the frozen
commit range 4779c0a..HEAD, the evidence files and reproduction commands,
and asked to check the shader changes, the grapheme representation, the
damage path, the acceptance states and the evidence figures against the
raw reports, with an explicit instruction not to modify files or trust the
written conclusions.

## Why it did not finish

The audit agent terminated on an API budget error:

`402 budget exceeded: daily limit $10.000000 would be exceeded`

It had not yet produced findings when it stopped. No audit verdict exists,
so none is recorded here: absence of findings is not a clean audit.

## Housekeeping from that run

The audit run left 19 orphaned `Xvfb` servers (64x64 screens on :91..:110)
with PID files in `/tmp/qaudit`. Each PID was re-verified against its
recorded PID file (executable `/usr/bin/Xvfb`, command line matching the
display number) and terminated with SIGTERM; none remains.

## What partially backs Q-G52 instead

- The dense path was audited mechanically by the equivalence suite
  (12 content types x geometry, damage, padding) and by core + sync
  validation (offscreen and real WSI).
- The grapheme change by a dedicated differential suite.
- The evidence registry by `tools/quasar-evidence-check.py` (fields,
  hashes, commits, raw artifacts, gate references).
- A reviewer wrote this report, which is not an independent review.

A genuine independent pass over the diff is still owed.
