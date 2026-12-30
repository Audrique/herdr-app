"""One private XTest connection for run.sh. Coordinates are window-relative."""

import os
import re
import signal
import socket
import struct
import sys
import time
from pathlib import Path

from Xlib import X, XK, display, error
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


def browser_child(count=None):
    # Only the app's own native view on this authenticated Xvfb.
    focused = d.get_input_focus().focus
    if focused in window.query_tree().children and focused.get_wm_name() == "Herdr Browser":
        pid = focused.get_full_property(pid_atom, X.AnyPropertyType)
        if pid:
            stat = Path(f"/proc/{pid.value[0]}/stat").read_text()
            if int(stat.rsplit(") ", 1)[1].split()[1]) == app_pid:
                return focused
    for slot in window.query_tree().children:
        if slot.get_wm_name() != "Herdr Browser" or focused not in slot.query_tree().children:
            continue
        if count is not None:
            try:
                children = sum(1 for c in slot.query_tree().children if c.get_full_property(pid_atom, X.AnyPropertyType))
            except error.BadWindow:
                return
            if children != count:
                return
        pid = focused.get_full_property(pid_atom, X.AnyPropertyType)
        if pid:
            config = os.environ["XDG_CONFIG_HOME"]
            if not config.startswith("/var/tmp/herdr-app-"):
                return
            args = Path(f"/proc/{pid.value[0]}/cmdline").read_bytes().split(b"\0")
            if any(os.fsencode("--user-data-dir=" + config + "/" + profile) in args
                   for profile in ("google-chrome", "cold-profile")):
                return focused


# Start away from the chrome and sidebar.
move(600, 400)
time.sleep(0.15)
move(610, 400)
print("ok")
for line in sys.stdin:
    command, _, value = line.rstrip("\n").partition(" ")
    args = value.split()
    if command in ("workspace-away", "workspace-back"):
        # Simulate the unmap/map pair used by X11 workspace managers.
        # Only touch the authenticated fixture window identified above.
        if command == "workspace-away":
            window.unmap()
            expected = X.IsUnmapped
        else:
            window.map()
            window.set_input_focus(X.RevertToParent, X.CurrentTime)
            expected = X.IsViewable
        d.sync()
        if window.get_attributes().map_state != expected:
            sys.exit(f"Window did not change visibility for {command}")
        print("ok")
        continue
    if command in ("browser-slots", "browser-fullscreen", "browser-idle"):
        # Inspect only the direct children of the authenticated app window.
        deadline = time.monotonic() + 10
        while True:
            try:
                slots = [c for c in window.query_tree().children if c.get_wm_name() == "Herdr Browser"]
                visible = [slot for slot in slots if slot.get_attributes().map_state == X.IsViewable]
                if command == "browser-idle" and len(visible) == 1:
                    # Wait for the browser itself, not just its empty slot.
                    if d.get_input_focus().focus == window and any(
                        c.get_attributes().map_state == X.IsViewable and c.get_full_property(pid_atom, X.AnyPropertyType)
                        for c in visible[0].query_tree().children
                    ):
                        break
                elif command == "browser-fullscreen" and len(visible) == 1:
                    frame = window.get_geometry()
                    bounds = visible[0].get_geometry()
                    if (bounds.x, bounds.y, bounds.width, bounds.height) == (0, 0, frame.width, frame.height):
                        break
                elif command == "browser-slots" and [len(visible), len(slots) - len(visible)] == list(map(int, args)):
                    break
            except error.BadWindow:
                pass  # A closed helper can disappear between X11 requests.
            if time.monotonic() >= deadline:
                sys.exit(f"Unexpected browser geometry or visibility for {command} {value}")
            time.sleep(.1)
        print("ok")
        continue
    if command.startswith("native-"):
        command = command.removeprefix("native-")
        deadline = time.monotonic() + 15
        count = int(value) if command == "ready" and value else None
        while not (child := browser_child(count)):
            if command != "ready" or time.monotonic() >= deadline:
                sys.exit("Expected focused native browser child")
            time.sleep(0.1)
        size = child.get_geometry()
        if command == "ready":
            print("ok")
            continue
        if command in ("move", "click", "ctrl-click", "pixel"):
            x, y = map(int, args[:2])
            if x < 0:
                x += size.width
            if not (0 <= x < size.width and 0 <= y < size.height):
                sys.exit("Outside the browser surface")
            if command == "pixel":
                point = root.translate_coords(child, x, y)
                while True:
                    pixel = root.get_image(point.x, point.y, 1, 1, X.ZPixmap, 0xFFFFFFFF)
                    if pixel.data[:3][::-1].hex() == args[2]:
                        break
                    if time.monotonic() >= deadline:
                        sys.exit("Expected browser fixture pixel")
                    time.sleep(0.1)
                print("ok")
                continue
            point = window.translate_coords(child, x, y)
            args[:2] = [point.x, point.y]
    elif d.get_input_focus().focus != window:
        sys.exit("Lost debug window focus")
    if command == "drag":
        move(*args[:2])
        xtest.fake_input(d, X.ButtonPress, 1)
        d.sync()
        time.sleep(0.08)
        move(*args[2:])
        time.sleep(0.08)
        xtest.fake_input(d, X.ButtonRelease, 1)
    elif command in ("move", "click", "ctrl-click"):
        move(*args[:2])
        time.sleep(0.08)
        if command in ("click", "ctrl-click"):
            if command == "ctrl-click":
                control = d.keysym_to_keycode(XK.string_to_keysym("Control_L"))
                xtest.fake_input(d, X.KeyPress, control)
            xtest.fake_input(d, X.ButtonPress, 1)
            xtest.fake_input(d, X.ButtonRelease, 1)
            if command == "ctrl-click":
                xtest.fake_input(d, X.KeyRelease, control)
            for key in args[2:]:  # Click and type in the same event batch.
                stroke(key)
    elif command == "defer-browser":
        root.change_attributes(event_mask=X.SubstructureRedirectMask | X.SubstructureNotifyMask)
    elif command == "map-browser":
        # Act as the WM for one map on the authenticated, otherwise
        # unmanaged Xvfb. A premature reparent loses focus on withdrawal.
        signal.alarm(8)
        while (request := d.next_event()).type != X.MapRequest:
            if request.type == X.ReparentNotify:
                sys.exit("Browser attached before its first map request")
        child = request.window
        pid = child.get_full_property(pid_atom, X.AnyPropertyType)
        if not pid or pid.value[0] != int(value):
            sys.exit("Unexpected map request outside the fixture browser")
        time.sleep(0.15)
        if child.query_tree().parent != root or child.get_attributes().override_redirect:
            sys.exit("Browser attached before its first map")
        root.change_attributes(event_mask=X.NoEventMask)
        child.map()
        # A WM can give the new top-level focus before Herdr withdraws it.
        # Its unmap then reverts focus to the root, not to the app.
        child.set_input_focus(X.RevertToParent, X.CurrentTime)
        signal.alarm(0)
    elif command == "clipboard":
        # Read only this driver's authenticated Xvfb. Never print the selection.
        signal.alarm(3)
        clipboard = d.intern_atom("CLIPBOARD")
        utf8 = d.intern_atom("UTF8_STRING")
        prop = d.intern_atom("HERDR_TEST_CLIPBOARD")
        request = root.create_window(0, 0, 1, 1, 0, X.CopyFromParent)
        request.convert_selection(clipboard, utf8, prop, X.CurrentTime)
        d.flush()
        while d.next_event().type != X.SelectionNotify:
            pass
        result = request.get_full_property(prop, utf8)
        request.destroy()
        signal.alarm(0)
        if result is None or result.value != value.encode():
            sys.exit("Unexpected private clipboard value")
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
