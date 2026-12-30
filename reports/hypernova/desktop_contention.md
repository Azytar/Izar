# HYPERNOVA Phase XI: desktop contention

Date: 2026-12-04. Branch `engineering/izar-hypernova`. Measured on Xvfb
`:58` with the release binary, a 120x40 terminal, `max_fps=120`, blink off,
the ascii-mix corpus written into the terminal's pts, `IZAR_PERF=1`, 5 s
windows, two interleaved rounds per condition. Contention is two CPU-bound
processes (`while True: pass`) started for the duration of the window, so
the terminal shares the 4 hardware threads with real competitors.

## Measured

| condition | ingest MB/s | render calls/s |
| --- | --- | --- |
| alone | 5.90 / 5.63 | 48.95 / 48.91 |
| 1 busy process | 4.58 / 4.37 | 38.94 / 39.96 |
| 2 busy processes | 2.81 / 2.56 | 31.56 / 32.12 |

## Reading

The terminal keeps presenting under contention: the cadence drops from ~49/s
to ~39/s with one competitor and ~32/s with two, and ingest falls with it
(5.9 -> 4.6 -> 2.7 MB/s). Nothing stalls or spins: the render cadence falls
smoothly, which means the loop keeps servicing the PTY and X11 between
frames and the drain budget keeps the pts from backpressuring.

The drop is larger than the CPU share alone would suggest because the event
loop is single-threaded by design (one thread for events, parser and
renderer). Under contention, every stage of a frame - parse, prepare,
present - queues behind the scheduler, and the software present inside
`vkQueuePresentKHR` holds the thread for 5-13 ms. The terminal cannot use
the other cores, but it also does not lose work: ingest is lower only
because the writes stall on a full kernel buffer while the terminal is
between drains.

The first version of this probe put the busy load in Python threads inside
the writer process; that starved the writer itself (ingest fell to 0.5 MB/s
with the terminal at ~13 renders/s), which measures the probe, not the
terminal. The numbers above use separate burner processes.

## Verdict for Phase XI

No change is proposed. The single-threaded loop degrades gracefully under
contention (no unbounded queue, no busy wait, no stall), and the design
constraint "no worker threads, no async runtime" is what keeps the terminal
predictable. A terminal that kept 49/s under two CPU hogs would need more
cores than this machine has.
