"""One private XTest connection for run.sh. Coordinates are window-relative."""

import os
import re
import socket
import struct
import sys
import time

from Xlib import X, XK, display
from Xlib.ext import xtest

server_pid, app_pid = map(int, sys.argv[1:])
address = os.environ["DISPLAY"]
if not re.fullmatch(r":[0-9]+", address):
    sys.exit("Expected a private X display")

d = display.Display(address)
# Verify the connected peer before setting focus or synthesizing any events.
cred = d.display.socket.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12)
peer, uid, _ = struct.unpack("iII", cred)
if peer != server_pid or uid != os.getuid():
    sys.exit(f"Not our Xvfb socket: {address}, peer {peer}, expected {server_pid}")
root = d.screen().root
pid_atom = d.intern_atom("_NET_WM_PID")


def find(parent):
    for child in parent.query_tree().children:
        if child.get_wm_class() == (os.environ["HERDR_APP_ID"],) * 2:
            pid = child.get_full_property(pid_atom, X.AnyPropertyType)
            if pid and pid.value[0] == app_pid and child.get_attributes().map_state == X.IsViewable:
                return child
        nested = find(child)
        if nested:
            return nested


deadline = time.monotonic() + 10
while not (window := find(root)):
    if time.monotonic() >= deadline:
        sys.exit(f"No mapped window for debug app PID {app_pid}")
    time.sleep(0.1)
size = window.get_geometry()
if (size.width, size.height) != (1280, 800):
    sys.exit(f"Expected a 1280x800 client area, got {size.width}x{size.height}")
window.set_input_focus(X.RevertToParent, X.CurrentTime)


def move(x, y):
    point = root.translate_coords(window, int(x), int(y))
    xtest.fake_input(d, X.MotionNotify, x=point.x, y=point.y)
    d.sync()


def stroke(chord):
    *mods, key = chord.split("+")
    sym = ord(key) if len(key) == 1 else XK.string_to_keysym(key)
    code, level = next(iter(d.keysym_to_keycodes(sym)), (0, 0))
    if not code or level > 1:
        raise ValueError(f"Not a US key: {chord!r}")
    if level == 1 and "shift" not in mods:
        mods.append("shift")
    names = {"shift": "Shift_L", "ctrl": "Control_L", "alt": "Alt_L"}
    codes = [d.keysym_to_keycode(XK.string_to_keysym(names[m])) for m in mods] + [code]
    for c in codes:
        xtest.fake_input(d, X.KeyPress, c)
    for c in reversed(codes):
        xtest.fake_input(d, X.KeyRelease, c)


# Start away from the chrome and sidebar.
move(600, 400)
time.sleep(0.15)
move(610, 400)
print("ok")
for line in sys.stdin:
    command, _, value = line.rstrip("\n").partition(" ")
    args = value.split()
    if d.get_input_focus().focus != window:
        sys.exit("Lost debug window focus")
    if command in ("move", "click"):
        move(*args[:2])
        time.sleep(0.08)
        if command == "click":
            xtest.fake_input(d, X.ButtonPress, 1)
            xtest.fake_input(d, X.ButtonRelease, 1)
            for key in args[2:]:  # Click and type in the same event batch.
                stroke(key)
    elif command == "resize":
        width, height = map(int, args)
        window.configure(width=width, height=height)
        d.sync()
        size = window.get_geometry()
        if (size.width, size.height) != (width, height):
            sys.exit(f"Expected a {width}x{height} client area, got {size.width}x{size.height}")
        time.sleep(0.35)  # Let the app relayout and paint before the next screenshot.
    elif command in ("key", "text"):
        delay = 0.045
        if args[0] == "--delay":
            delay = int(args[1]) / 1000
            args = args[2:]
        for key in value if command == "text" else args:
            stroke(key)
            if delay:
                d.sync()
                time.sleep(delay)
    else:
        sys.exit(f"Unknown command: {command}")
    d.sync()
    print("ok")
