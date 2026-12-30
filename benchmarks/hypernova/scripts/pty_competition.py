"""Terminal-vs-terminal ingestion comparison: write the corpus into each
terminal's pts slave (found through its process tree) and time the writes.
The slave is the fd that reaches the emulator as child output; a reopened
/ptmx fd is a fresh pty on this kernel and a reopened slave never reaches the
master. Usage: pty_competition.py <izar-binary> [seconds] [display]
"""
import os, subprocess, sys, time, tempfile, threading
from pathlib import Path

CORPUS = Path('/home/axiom/Proyectos/Aura/benchmarks/hypernova/corpus/ascii-mix.txt')
SECS = float(sys.argv[2]) if len(sys.argv) > 2 else 8
DISPLAY = sys.argv[3] if len(sys.argv) > 3 else os.environ.get("DISPLAY", ":58")


def descendants(pid):
    out = [pid]
    try:
        for child in Path(f'/proc/{pid}/task/{pid}/children').read_text().split():
            out.extend(descendants(int(child)))
    except FileNotFoundError:
        pass
    return out


def find_slave(pid):
    """The terminal owns the ptmx; its shell child holds the pts slave, which
    is the fd whose writes reach the emulator as child output."""
    for _ in range(150):
        for p in descendants(pid):
            try:
                for e in sorted(os.listdir(f'/proc/{p}/fd')):
                    try:
                        tgt = os.readlink(f'/proc/{p}/fd/{e}')
                    except FileNotFoundError:
                        continue
                    if tgt.startswith('/dev/pts/'):
                        return f'/proc/{p}/fd/{e}'
            except FileNotFoundError:
                pass
        time.sleep(0.1)
    return None


def run(name, argv, conf=None):
    corpus = CORPUS.read_bytes()
    with tempfile.TemporaryDirectory() as root:
        err = open(Path(root, 'stderr'), 'w')
        env = dict(os.environ, DISPLAY=DISPLAY, SHELL='/bin/cat', IZAR_PERF='1')
        if conf is not None:
            c = Path(root, 'config.toml'); c.write_text(conf)
            argv = argv + ['--config-file', str(c)]
        proc = subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=err,
                                stderr=err, env=env, cwd=root)
        path = find_slave(proc.pid)
        if path is None:
            err.close()
            proc.terminate(); proc.wait(5)
            print(f'== {name}\n  no PTY slave found')
            return
        fd = os.open(path, os.O_RDWR | os.O_NOCTTY)
        time.sleep(1.5)
        os.set_blocking(fd, False)
        total = 0; off = 0; chunk = 64 * 1024
        t0 = time.monotonic()
        while time.monotonic() - t0 < SECS:
            try:
                n = os.write(fd, corpus[off:off + chunk])
                total += n
                off = (off + n) % (len(corpus) - chunk)
            except BlockingIOError:
                time.sleep(0.0002)
        dt = time.monotonic() - t0
        os.close(fd)
        proc.terminate(); proc.wait(10); err.close()
        text = Path(root, 'stderr').read_text(errors='replace')
        perf = [l.strip() for l in text.splitlines() if ' perf: ' in l and 'p50=' in l
                and (' frame_total ' in l or ' present_call ' in l or ' parse ' in l
                     or ' pty_to_present ' in l)]
        print(f'== {name}')
        print(f'  sent {total/1e6:.2f} MB in {dt:.1f}s = {total/1e6/dt:.2f} MB/s')
        for l in perf:
            print('   ', l)


if __name__ == '__main__':
    izar = Path(sys.argv[1]).resolve()
    run('izar', [str(izar)], conf='[window]\ncolumns=120\nlines=40\n[cursor]\nblink=false\n')
    run('xterm', ['/usr/sbin/xterm', '-geometry', '120x40'])
    run('alacritty', ['/usr/sbin/alacritty'])
    run('wezterm', ['/usr/sbin/wezterm'])
    run('kitty', ['/usr/sbin/kitty'])
