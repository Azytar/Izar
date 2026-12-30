# chronos

Interleaved A/A and A/B timing runner. It records every raw sample as JSONL
(with host conditions), then reports the median, MAD, percentiles and a
percentile-bootstrap 95 % confidence interval for the difference of medians.

It is a standalone workspace (`[workspace]` is empty) so it never becomes a
dependency of the terminal crates.

```sh
cargo build --release

# A/A control: the same command in both arms.
target/release/chronos --pairs 100 --seed 7 \
  --a 'target/release/chronos burn --units 30000000' \
  --b 'target/release/chronos burn --units 30000000' \
  --label-a AA1 --label-b AA2 \
  --out raw.jsonl --summary summary.json

# Positive control: the second arm does 10 % more work.
target/release/chronos --pairs 100 --seed 11 \
  --a 'target/release/chronos burn --units 30000000' \
  --b 'target/release/chronos burn --units 33000000' \
  --label-a BASE --label-b PLUS10 \
  --out ab.jsonl --summary ab.json
```

`difference.significant` is true only when the bootstrap interval excludes
zero. Arm order is randomized per pair from `--seed`, so a drift in host load
cannot systematically favour one arm. Host conditions are recorded, never
controlled: the runner does not pin CPU or GPU frequencies.
