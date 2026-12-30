import os, subprocess, sys, time, tempfile
from pathlib import Path
CORPUS = Path('/home/axiom/Proyectos/Aura/benchmarks/hypernova/corpus/ascii-mix.txt').read_bytes()
SECS = float(os.environ.get('SECS', '8'))
def descendants(pid):
    out = [pid]
    try:
        for c in Path(f'/proc/{pid}/task/{pid}/children').read_text().split():
            out.extend(descendants(int(c)))
    except FileNotFoundError:
        pass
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
    return None
def run(label, binary, conf):
    with tempfile.TemporaryDirectory() as root:
        c = Path(root, 'c.toml'); c.write_text(conf)
        err = open(Path(root, 'stderr'), 'w')
        env = dict(os.environ, DISPLAY=os.environ.get('DISPLAY', ':58'), SHELL='/bin/cat', IZAR_PERF='1')
        proc = subprocess.Popen([binary, '--config-file', str(c)], stdin=subprocess.DEVNULL, stdout=err, stderr=err, env=env, cwd=root)
        path = find_slave(proc.pid)
        if path is None:
            proc.terminate(); proc.wait(5); err.close(); print(label, 'no slave'); return
        fd = os.open(path, os.O_RDWR | os.O_NOCTTY); time.sleep(1.5); os.set_blocking(fd, False)
        total = 0; off = 0; t0 = time.monotonic()
        while time.monotonic() - t0 < SECS:
            try:
                n = os.write(fd, CORPUS[off:off+65536]); total += n; off = (off + n) % (len(CORPUS) - 65536)
            except BlockingIOError: time.sleep(0.0002)
        dt = time.monotonic() - t0
        os.close(fd); proc.terminate(); proc.wait(10); err.close()
        text = Path(root, 'stderr').read_text(errors='replace')
        stages = {}
        for line in text.splitlines():
            if ' perf: ' in line and 'p50=' in line:
                name = line.split(' perf: ')[1].split()[0]
                stages[name] = line.split('p50=')[1].split()[0]
        keep = ' '.join(f'{k}={stages[k]}' for k in ('parse','prepare','present_call','frame_total','pty_to_present') if k in stages)
        print(f'{label}: {total/1e6/dt:.2f} MB/s  {keep}')
for binary, name in (('/tmp/hn/target-opK/release/izar', 'izar'), ('/home/axiom/Proyectos/Aura/target/release/izar', 'izar-HEAD')):
    if Path(binary).exists():
        for fps in (120, 60, 30):
            run(f'{name} max_fps={fps}', binary, f'[window]\ncolumns=120\nlines=40\nmax_fps={fps}\n[cursor]\nblink=false\n')
