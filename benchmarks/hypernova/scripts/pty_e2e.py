#!/usr/bin/env python3
"""HYPERNOVA end-to-end PTY->parser->grid->present throughput probe.

The child (SHELL) produces output on the PTY slave side, exactly like a real
program; the terminal's own PTY master is never written from outside (writes
there are input to the child and go through the line discipline, which is not
the output path being measured).

Throughput is the terminal's rchar growth on /proc/<pid>/io, so every byte the
kernel hands the parser is counted; KiB/s is the sustained pipeline rate.

Usage: pty_e2e.py <binary> <generator> [seconds] [display] [config-extra]
  generator: 'corpus' (repeat the hypernova corpus) or 'short' (11-byte lines)
"""
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

binary = str(Path(sys.argv[1]).resolve())
generator = sys.argv[2] if len(sys.argv) > 2 else 'short'
secs = float(sys.argv[3]) if len(sys.argv) > 3 else 6
display = sys.argv[4] if len(sys.argv) > 4 else ':58'
extra = sys.argv[5] if len(sys.argv) > 5 else ''

here = Path(__file__).resolve().parent
corpus = here.parent / 'corpus' / 'ascii-mix.txt'
script = Path(tempfile.mkdtemp(prefix='hn-gen-')) / 'gen.sh'
if generator == 'corpus':
    script.write_text(f'#!/bin/sh\nwhile :; do cat {corpus}; done\n')
else:
    script.write_text('#!/bin/sh\nwhile :; do printf "hello world\\n"; done\n')
script.chmod(0o755)

config = ('[general]\nlive_config_reload=false\n[window]\ncolumns=120\nlines=40\n'
          + extra
          + '[cursor]\nblink=false\n[scrollback]\nlines=10000\n')
env = dict(os.environ, DISPLAY=display, IZAR_PERF='1', SHELL=str(script))
with tempfile.TemporaryDirectory(prefix='hypernova-e2e-') as root:
    conf = Path(root, 'config.toml')
    conf.write_text(config)
    err = open(Path(root, 'stderr'), 'w')
    proc = subprocess.Popen([binary, '--config-file', str(conf)], stdin=subprocess.DEVNULL,
                            stdout=err, stderr=err, env=env, cwd=root)
    time.sleep(2)
    if proc.poll() is not None:
        sys.exit(f'terminal exited early: {Path(root, "stderr").read_text(errors="replace")[-1500:]}')
    def rchar():
        return int(Path(f'/proc/{proc.pid}/io').read_text().split('rchar: ')[1].split()[0])
    r0, t0 = rchar(), time.monotonic()
    time.sleep(secs)
    r1, t1 = rchar(), time.monotonic()
    proc.terminate()
    proc.wait(10)
    err.close()
    text = Path(root, 'stderr').read_text(errors='replace')

print(f'{generator}: {(r1 - r0) / (t1 - t0) / 1024:.0f} KiB/s parsed over {t1 - t0:.1f}s ({binary.split("/")[-1]})')
for line in text.splitlines():
    if 'render_calls/s' in line or 'present_call' in line or 'parse n=' in line or 'pty_to_present' in line:
        print('   ', line.strip())
