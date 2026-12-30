#!/usr/bin/env python3
"""HYPERNOVA e2e PTY->parser->grid throughput probe.

Writes a corpus into the terminal's own PTY master with a quiet child
(cat reads but never echoes back through the terminal), so the measured
work is exactly what the parser+grid do for received output. The write
side back-pressures on the terminal, so bytes/sec is the pipeline rate.

Usage: pty_throughput.py <binary> <corpus> [seconds] [display]
"""
import os
import re
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

binary = str(Path(sys.argv[1]).resolve())
corpus = Path(sys.argv[2])
secs = float(sys.argv[3]) if len(sys.argv) > 3 else 20
display = sys.argv[4] if len(sys.argv) > 4 else ':58'

CONFIG = '''[window]
columns=120
lines=40
[cursor]
blink=false
[scrollback]
lines=10000
'''

data = corpus.read_bytes()
env = dict(os.environ, DISPLAY=display, IZAR_PERF='1', SHELL='/bin/cat')
with tempfile.TemporaryDirectory(prefix='hypernova-pty-') as root:
    conf = Path(root, 'config.toml')
    conf.write_text(CONFIG)
    err = open(Path(root, 'stderr'), 'w')
    proc = subprocess.Popen([binary, '--config-file', str(conf)],
                            stdin=subprocess.DEVNULL, stdout=err, stderr=err,
                            env=env, cwd=root)
    fd = None
    deadline = time.monotonic() + 10
    while fd is None and time.monotonic() < deadline and proc.poll() is None:
        for entry in Path(f'/proc/{proc.pid}/fd').iterdir():
            try:
                target = os.readlink(entry)
            except OSError:
                continue
            if target == '/dev/ptmx':
                # The terminal's own master: opening the path again would
                # create a different PTY.
                fd = os.open(f'/proc/{proc.pid}/fd/{entry.name}', os.O_RDWR | os.O_NOCTTY)
                break
        if fd is None:
            time.sleep(0.1)
    if fd is None:
        proc.terminate(); proc.wait(5); err.close()
        sys.exit(f'no PTY master found (exit {proc.returncode}): '
                 + Path(root, 'stderr').read_text(errors='replace')[-2000:])
    time.sleep(1.0)
    os.set_blocking(fd, False)
    sent = [0]
    written = [0]
    stop = threading.Event()

    def writer():
        chunk = 64 * 1024
        while not stop.is_set():
            offset = written[0] % max(len(data) - chunk, 1)
            try:
                n = os.write(fd, data[offset:offset + chunk])
            except BlockingIOError:
                time.sleep(0.0005)
                continue
            except (BrokenPipeError, OSError):
                break
            written[0] += n
            sent[0] += n

    t = threading.Thread(target=writer, daemon=True)
    t.start()
    time.sleep(secs)
    stop.set()
    t.join(timeout=5)
    proc.terminate()
    proc.wait(10)
    err.close()
    text = Path(root, 'stderr').read_text(errors='replace')

mb = sent[0] / 1e6
print(f'MB/s={mb / secs:.1f} sent_MB={mb:.1f} over {secs:.0f}s ({binary.split("/")[-1]})')
for line in text.splitlines():
    if re.match(r'\s*izar perf: (parse|pty|grid|frame_total)', line):
        print('   ', line.strip())
