# Draw a readable fixture. Record every SIGWINCH so transient resizes are visible.
import os
import signal
import sys
import tty

home, side, description = sys.argv[1:]
if os.environ["HOME"] != home or not home.startswith("/var/tmp/herdr-app-") or not side.isalpha():
    sys.exit("Expected a terminal in the test home")
print(f"\033[1m{side.upper()} TERMINAL\033[0m\n{description}\nSynthetic Herdr Desktop fixture", flush=True)


def record_size(*_):
    with open(os.path.join(home, side + ".grid"), "a") as log:
        size = os.get_terminal_size()
        print(size.columns, size.lines, file=log)


signal.signal(signal.SIGWINCH, record_size)
record_size()
tty.setraw(0)
with open(os.path.join(home, side + ".input"), "wb", buffering=0) as log:
    while data := os.read(0, 4096):
        log.write(data)
