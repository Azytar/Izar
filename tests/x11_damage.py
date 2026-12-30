#!/usr/bin/env python3
"""Compare retained swapchain images with full redraws on a dedicated X11 display."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import tty

from x11_daily_use import capture, run, wait_for, window_for


def updates():
    line = "ab界e\u0301" * 15 + "\r\n"
    yield "scroll", "\x1b[?25l" + line * 300
    yield "repeat", line * 50
    yield "partial", "ab界e\u0301" * 7
    yield "changed mark", "\x1b[3;5He\u0308"
    yield "wide spacer", "\x1b[4;4HZ"
    yield "separated bands", "\x1b[2;1Hone\x1b[9;1Htwo"
    yield "bridge", "\x1b[2;1H" + "bridge\r\n" * 8
    yield "decoration", "\x1b[4;58:5:1m\x1b[7;1Hunderline\x1b[0m"
    yield "underline color", "\x1b[4;58:5:2m\x1b[7;1Hunderline\x1b[0m"
    yield "show cursor", "\x1b[2;1H\x1b[?25h"
    yield "move cursor", "\x1b[5;3H"
    yield "cursor style", "\x1b[6 q"
    yield "hide and write", "\x1b[?25l\x1b[8;1H\x1b[41mcolor\x1b[0m"
    yield "alternate", "\x1b[?1049h\x1b[2J\x1b[H" + line * 20
    yield "restore", "\x1b[?1049l"


def child():
    tty.setraw(0)
    for index, (_, text) in enumerate(updates()):
        data = memoryview(f"{text}\x1b]0;DAMAGE_{index}\a".encode())
        while data:
            data = data[os.write(1, data):]
        if not os.read(0, 1):
            break


def snapshots(binary, root, damage):
    config = root / "config.toml"
    config.write_text(
        "[general]\nlive_config_reload=false\n[window]\ncolumns=80\nlines=12\n"
        "padding_x=3\npadding_y=5\n[cursor]\nblink=false\n[shell]\n"
        f"program={json.dumps(sys.executable)}\n"
        f"args=[{json.dumps(str(Path(__file__).resolve()))}, \"--child\"]\n"
    )
    images = {}
    env = dict(os.environ, IZAR_DAMAGE=str(damage))
    app = subprocess.Popen([binary, "--config-file", config], env=env)
    try:
        window = window_for(app)
        for index, (name, _) in enumerate(updates()):
            if index:
                run("xdotool", "key", "space")
            expected = f"DAMAGE_{index}".encode()
            wait_for(
                lambda: run("xdotool", "getwindowname", window).strip() == expected,
                f"PTY did not reach {name}",
            )
            # A title acknowledges parsing. Wait for the separately paced
            # presentation and check that consecutive captures agree.
            path = root / "frame.xwd"
            previous = None

            def stable():
                nonlocal previous
                time.sleep(0.05)
                image = capture(window, path)
                old, previous = previous, image
                return image if image == old else None

            images[name] = wait_for(stable, f"unstable pixels at {name}")
    finally:
        app.terminate()
        app.wait(timeout=8)
    assert app.returncode == 0, app.returncode
    return images


def main():
    for tool in ["xdotool", "xdpyinfo", "xwd", "magick"]:
        if not shutil.which(tool):
            print(f"SKIP: {tool} unavailable")
            return 77
    if subprocess.run(["xdpyinfo"], capture_output=True).returncode:
        print("SKIP: no live X11 display")
        return 77
    binary = Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/izar").resolve()
    with tempfile.TemporaryDirectory(prefix="izar-damage-") as directory:
        reference = snapshots(binary, Path(directory), 0)
        actual = snapshots(binary, Path(directory), 1)
    assert reference["scroll"] == reference["repeat"]
    assert reference["repeat"] != reference["partial"]
    for name, image in reference.items():
        assert actual[name] == image, f"partial repaint differs at {name}"
    print(f"PASS: {len(actual)} native frames match full repaint pixel for pixel")
    return 0


if __name__ == "__main__":
    if sys.argv[1:] == ["--child"]:
        child()
    else:
        sys.exit(main())
