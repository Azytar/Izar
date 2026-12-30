"""Feed bytes to a process's PTY master, as a terminal emulator's child would.

Usage: pty_feed.py <pid> <source> <bytes> [master-fd]
"""
import os, sys, time

pid, source, limit = int(sys.argv[1]), sys.argv[2], int(sys.argv[3])
fd_path = sys.argv[4] if len(sys.argv) > 4 else "0"
fd = os.open(f"/proc/{pid}/fd/{fd_path}", os.O_WRONLY | os.O_NONBLOCK)
sent = 0
if source == "seq":
    payload = "".join(f"{i}\r\n" for i in range(1, 400000)).encode()
elif source == "btop":
    payload = b"btop\r"
elif source == "yes":
    payload = b"".join(f"line {i} with some text and \x1b[3{i % 8}m color\x1b[0m\r\n" for i in range(400000)).encode()
while sent < min(limit, len(payload)):
    try:
        sent += os.write(fd, payload[sent:sent + 65536])
    except BlockingIOError:
        # The terminal drains the PTY in its event loop; give it a turn.
        time.sleep(0.05)
os.close(fd)
print(f"fed {sent} bytes")
