import os, subprocess, time, tempfile
from pathlib import Path
CORPUS = Path('/home/axiom/Proyectos/Aura/benchmarks/hypernova/corpus/ascii-mix.txt').read_bytes()
def descendants(pid):
    out = [pid]
    try:
        for c in Path(f'/proc/{pid}/task/{pid}/children').read_text().split():
            out.extend(descendants(int(c)))
    except FileNotFoundError: pass
    return out
def find_slave(pid):
    for _ in range(150):
        for p in descendants(pid):
            try:
                for e in sorted(os.listdir(f'/proc/{p}/fd')):
                    try: tgt = os.readlink(f'/proc/{p}/fd/{e}')
                    except FileNotFoundError: continue
                    if tgt.startswith('/dev/pts/'): return f'/proc/{p}/fd/{e}'
            except FileNotFoundError: pass
        time.sleep(0.1)
def run(label, fps, payload, secs=8):
    with tempfile.TemporaryDirectory() as root:
        c = Path(root, 'c.toml'); c.write_text(f'[window]\ncolumns=120\nlines=40\nmax_fps={fps}\n[cursor]\nblink=false\n')
        err = open(Path(root, 'stderr'), 'w')
        env = dict(os.environ, DISPLAY=':58', SHELL='/bin/cat', IZAR_PERF='1')
        proc = subprocess.Popen(['/tmp/hn/target-opK/release/izar', '--config-file', str(c)], stdin=subprocess.DEVNULL, stdout=err, stderr=err, env=env, cwd=root)
        fd = os.open(find_slave(proc.pid), os.O_RDWR | os.O_NOCTTY); time.sleep(1.5); os.set_blocking(fd, False)
        total = 0; off = 0; t0 = time.monotonic()
        while time.monotonic() - t0 < secs:
            try:
                n = os.write(fd, payload[off:off+65536]); total += n; off = (off + n) % (len(payload) - 65536)
            except BlockingIOError: time.sleep(0.0002)
        dt = time.monotonic() - t0
        os.close(fd); proc.terminate(); proc.wait(10); err.close()
        text = Path(root, 'stderr').read_text(errors='replace')
        calls = [l for l in text.splitlines() if 'render_calls=' in l]
        p2p = [l for l in text.splitlines() if ' pty_to_present ' in l]
        pres = [l for l in text.splitlines() if ' present_call ' in l]
        print(label, f'{total/1e6/dt:.2f} MB/s', 'calls/s=' + (calls[0].split('render_calls/s=')[1].split()[0] if calls else '?'),
              'present=' + (pres[0].split('p50=')[1].split()[0] if pres else '?'),
              'p2p=' + (p2p[0].split('p50=')[1].split()[0] if p2p else '?'))
for fps in (1000, 500, 240, 120):
    run(f'corpus fps={fps}', fps, CORPUS)
