"""Own only new X11 windows created for this panel. Chrome/Firefox keep
their own profile, compositor and input. No debugging or page capture.
"""
from collections import deque
from html import escape
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import select
import subprocess
import sys
import threading
import time

try:
    from Xlib import X, XK, Xutil, display, error
    from Xlib.protocol import event
except ImportError:
    sys.exit(6)


class Ticket:
    """A fresh local start page identifies the requested window even for an
    already-running browser. Release the destination only after attachment.
    """
    def __init__(self, config, url):
        self.title = "Herdr " + secrets.token_hex(16)
        self.ready = threading.Event()
        self.requested = threading.Event()
        self.claim = threading.Lock()
        self.window = None
        self.activate = url is not None
        self.deadline = time.monotonic() + 15
        self.cancelled = False
        self.new_tab = url is None
        args = [config["program"], *config["args"]]
        if config["chromium"]:
            # A unique user title lets us match Chromium's own New Tab
            # without a local request or a temporary entry in its history.
            args.append("--window-name=" + self.title)
            if self.new_tab:
                self.args = [*args, "chrome://newtab/"]
                self.server = None
                self.requested.set()
                return
        path = "/" + secrets.token_urlsafe(24)
        ticket = self

        class Start(BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def do_GET(self):
                if self.path != path or self.headers.get("Host") != host or not ticket.claim.acquire(False):
                    self.send_error(404)
                    return
                self.send_response(200)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.send_header("Cache-Control", "no-store")
                self.send_header("Referrer-Policy", "no-referrer")
                self.send_header("Content-Security-Policy", "default-src 'none'; frame-ancestors 'none'")
                self.end_headers()
                # Flush enough HTML for browsers to publish the title before EOF.
                self.wfile.write(f"<!doctype html><title>{ticket.title}</title>".encode() + b" " * 2048)
                ticket.requested.set()
                ticket.ready.wait()
                if not ticket.cancelled:
                    self.wfile.write(f'<meta http-equiv="refresh" content="0;url={escape(url or "about:blank")}">'.encode())

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Start)
        host = f"127.0.0.1:{self.server.server_port}"
        threading.Thread(target=self.server.serve_forever, args=(.05,), daemon=True).start()
        self.args = [*args, "http://" + host + path]

    def finish(self, cancelled):
        self.cancelled = cancelled
        self.ready.set()
        if self.server:
            self.server.shutdown()
            self.server.server_close()


class Panel:
    def __init__(self, parent):
        self.x = display.Display()
        self.root = self.x.screen().root
        self.parent = self.x.create_resource_object("window", parent)
        self.slot = self.parent.create_window(
            0, 0, 1, 1, 0, X.CopyFromParent, X.InputOutput, X.CopyFromParent,
            background_pixel=0x17191D, override_redirect=True,
        )
        self.slot.set_wm_name("Herdr Browser")
        self.slot.change_attributes(event_mask=X.StructureNotifyMask)
        # When GPUI has focus, X11 can still send keystrokes to a descendant
        # under the pointer. Cover the page with an input-only surface then.
        self.shield = self.slot.create_window(0, 0, 1, 1, 0, 0, X.InputOnly, X.CopyFromParent)
        self.rect = None
        self.windows = []
        self.pending = None
        self.candidates = set()
        self.queue = deque()
        self.focus_new = False
        self.keys = []
        self.active = None
        self.resume = None
        self.config = None
        self.buffer = b""
        self.running = True

    @property
    def top(self):
        return self.windows[-1] if self.windows else None

    def begin(self):
        if not self.rect or not self.queue or self.pending:
            return
        # Listen only for new XIDs during this one launch. Never enumerate
        # existing windows or guess by focus, process name, or active tab.
        self.root.change_attributes(event_mask=X.SubstructureNotifyMask)
        self.x.sync()
        try:
            self.pending = Ticket(self.config, self.queue.popleft())
            if self.pending.new_tab:
                self.pending.activate = self.focus_new
                self.focus_new = False
            self.pending.process = subprocess.Popen(
                self.pending.args, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL, start_new_session=True,
            )
        except OSError:
            return self.reject()
        threading.Thread(target=self.pending.process.wait, daemon=True).start()

    def reject(self):
        # A failed routed link must never tear down a working page or
        # discard an unsaved form in a different window.
        self.root.change_attributes(event_mask=0)
        self.candidates.clear()
        ticket, self.pending = self.pending, None
        if ticket:
            ticket.finish(True)
        if not self.windows or (ticket and self.windows == [ticket.window]):
            raise RuntimeError("Browser launch failed")
        if ticket and ticket.window:
            self.close_child(ticket.window)
        self.x.flush()
        os.write(1, b"!")

    def matches(self, win):
        try:
            title = win.get_full_property(self.x.intern_atom("_NET_WM_NAME"), X.AnyPropertyType)
            if not title:
                return False
            text = bytes(title.value).decode("utf-8", "replace")
            marker = self.pending.title
            if text != marker and not text.startswith((marker + " - ", marker + " — ")):
                return False
            pid = win.get_full_property(self.x.intern_atom("_NET_WM_PID"), X.AnyPropertyType)
            role = win.get_full_property(self.x.intern_atom("WM_WINDOW_ROLE"), X.AnyPropertyType)
            # Chromium can set the title before its first MapRequest. Withdrawing
            # it then lets a tiling WM unmap the child after we give it focus.
            return (pid and len(pid.value) == 1 and Path(f"/proc/{pid.value[0]}").stat().st_uid == os.getuid()
                    and role and bytes(role.value) == b"browser"
                    and win.get_attributes().map_state == X.IsViewable)
        except (error.BadWindow, OSError):
            return False

    def attach(self, win):
        self.root.change_attributes(event_mask=0)
        self.candidates.clear()
        # Withdraw from the WM according to ICCCM 4.1.4. The MapRequest
        # can still be queued. Unmapping alone may leave a tiling WM
        # managing (and resizing) a window that is already inside the slot.
        win.change_attributes(override_redirect=True, event_mask=X.StructureNotifyMask | X.FocusChangeMask)
        win.unmap()
        self.root.send_event(event.UnmapNotify(event=self.root, window=win, from_configure=False),
                             event_mask=X.SubstructureRedirectMask | X.SubstructureNotifyMask)
        self.x.sync()
        deadline = time.monotonic() + 1
        while time.monotonic() < deadline:
            state = win.get_wm_state()
            if not state or state.state == Xutil.WithdrawnState:
                break
            time.sleep(.01)
        win.change_save_set(X.SetModeInsert)
        win.reparent(self.slot, 0, 0)
        self.x.sync()
        if win.query_tree().parent != self.slot:
            return self.reject()
        if self.top:
            self.blur()
            self.top.unmap()
        self.windows.append(win)
        self.pending.window = win
        self.grab_shortcuts()
        self.show()

    def show(self, activate=False):
        if not self.rect:
            return
        x, y, w, h = self.rect
        self.slot.configure(x=x, y=y, width=w, height=h)
        self.shield.configure(width=w, height=h)
        self.slot.map()
        if self.top:
            self.top.configure(x=0, y=0, width=w, height=h, border_width=0)
            self.top.map()
            if not self.active:
                self.shield.configure(stack_mode=X.Above)
                self.report(False)
            if activate:
                self.focus()
        self.x.flush()

    def grab_shortcuts(self):
        self.top.ungrab_key(X.AnyKey, X.AnyModifier)
        for key in self.keys:
            name = {"space": "space", "enter": "Return", "escape": "Escape"}.get(key["key"], key["key"])
            sym = XK.string_to_keysym(name) or XK.string_to_keysym(name.capitalize())
            code = self.x.keysym_to_keycode(sym)
            if not code:
                continue
            mask = sum(bit for flag, bit in (("ctrl", X.ControlMask), ("shift", X.ShiftMask),
                       ("alt", X.Mod1Mask), ("super", X.Mod4Mask)) if key[flag])
            for lock in (0, X.LockMask, X.Mod2Mask, X.LockMask | X.Mod2Mask):
                self.top.grab_key(code, mask | lock, False, X.GrabModeAsync, X.GrabModeAsync)

    def report(self, active):
        if self.active == active:
            return
        self.active = active
        if active:
            self.slot.ungrab_button(X.AnyButton, X.AnyModifier)
            self.shield.unmap()
        else:
            self.shield.configure(stack_mode=X.Above)
            self.shield.map()
            self.slot.grab_button(X.AnyButton, X.AnyModifier, False, X.ButtonPressMask,
                                  X.GrabModeSync, X.GrabModeAsync, X.NONE, X.NONE)
        self.x.flush()
        os.write(1, b"+" if active else b"-")

    def focus(self, edit=False):
        win = self.top
        if not self.rect or not win or win.get_attributes().map_state != X.IsViewable:
            return
        # A browser launch can take long enough for the user to switch apps.
        # Never take the keyboard from an unrelated window.
        if self.x.get_input_focus().focus not in (self.parent, self.slot, win, self.root, X.NONE, X.PointerRoot):
            return
        win.set_input_focus(X.RevertToParent, X.CurrentTime)
        self.x.sync()
        if self.x.get_input_focus().focus != win:
            return
        self.report(True)
        if edit and win.query_tree().parent == self.slot:
            # A fixed browser shortcut delivered only to this owned child.
            # Never synthesize desktop input or put an address on the clipboard.
            for kind, name, mask in (
                (event.KeyPress, "Control_L", 0), (event.KeyPress, "l", X.ControlMask),
                (event.KeyRelease, "l", X.ControlMask), (event.KeyRelease, "Control_L", X.ControlMask),
            ):
                key = kind(time=X.CurrentTime, root=self.root, window=win, child=X.NONE,
                           root_x=0, root_y=0, event_x=0, event_y=0, state=mask,
                           detail=self.x.keysym_to_keycode(XK.string_to_keysym(name)), same_screen=True)
                win.send_event(key, event_mask=X.KeyPressMask if kind == event.KeyPress else X.KeyReleaseMask)
            self.x.flush()

    def blur(self, *, after_launch=False):
        # Withdrawing a briefly focused new window can revert X11 focus
        # to the root. Restore Herdr, but never displace another app.
        focused = self.x.get_input_focus().focus
        if focused in (self.slot, self.top) or (after_launch and focused in (self.root, X.NONE, X.PointerRoot)):
            self.parent.set_input_focus(X.RevertToParent, X.CurrentTime)
        self.report(False)
        self.x.flush()

    def events(self):
        while self.x.pending_events():
            e = self.x.next_event()
            if e.type == X.CreateNotify and self.pending and not e.override:
                self.candidates.add(e.window)
            elif e.type == X.ConfigureNotify and e.window == self.top and self.rect:
                # Override-redirect children bypass ConfigureRequest.
                _, _, w, h = self.rect
                if (e.x, e.y, e.width, e.height) != (0, 0, w, h):
                    self.top.configure(x=0, y=0, width=w, height=h)
                    self.x.flush()
            elif e.type == X.DestroyNotify:
                self.candidates.discard(e.window)
                if e.window == self.slot:
                    self.running = False
                elif e.window in self.windows:
                    active = e.window == self.top
                    # FocusOut can arrive before DestroyNotify. X11 then
                    # reverts to the slot, which must never keep the keyboard.
                    restore = self.active or self.x.get_input_focus().focus == self.slot
                    self.windows.remove(e.window)
                    if self.pending and self.pending.window == e.window:
                        self.pending.finish(True)
                        self.pending = None
                    if active:
                        self.report(False)
                        if self.windows:
                            self.grab_shortcuts()
                            self.show(activate=restore)
                        elif not self.pending and not self.queue:
                            self.blur()
                            self.running = False
            elif e.type == X.ButtonPress and e.window == self.slot:
                self.focus()
                self.x.allow_events(X.ReplayPointer, e.time)
                self.x.flush()
            elif e.type == X.KeyPress and e.window == self.top:
                os.write(1, b"~")
                self.blur()
            elif e.type in (X.FocusIn, X.FocusOut) and e.window == self.top and e.mode == X.NotifyNormal:
                self.report(self.x.get_input_focus().focus == self.top)
        if not self.pending or not self.running:
            return
        ticket = self.pending
        if ticket.window is None:
            for win in list(self.candidates):
                if self.matches(win):
                    try:
                        self.attach(win)
                    except error.BadWindow:
                        self.reject()
                    return
        if not ticket.window or not ticket.requested.is_set():
            if ticket.process.returncode not in (0, None) or time.monotonic() > ticket.deadline:
                self.reject()
            return
        # A dialog can cover the panel while the browser starts. Release
        # the URL only once the attached child is visible again.
        try:
            if not self.rect or ticket.window.get_attributes().map_state != X.IsViewable:
                return
            if ticket.window.query_tree().parent != self.slot:
                return self.reject()
            if ticket.activate:
                self.focus(edit=ticket.new_tab)
            else:
                self.blur(after_launch=True)
        except error.BadWindow:
            return self.reject()
        ticket.finish(False)
        self.pending = None

    def control(self, line):
        if self.config is None:
            self.config = json.loads(line)
        elif line.startswith(b"keys "):
            self.keys = json.loads(line[5:]).get("leave", [])
            if self.top:
                self.grab_shortcuts()
        elif line == b"new":
            self.queue.append(None)
        elif line.startswith(b"open "):
            self.queue.append(line[5:].decode())
        elif line in (b"focus", b"edit"):
            # Insert may arrive before the first geometry or while Chrome
            # is creating its window. Apply it only to that new tab.
            if self.pending and self.pending.new_tab:
                self.pending.activate = True
            elif not self.top and self.queue and self.queue[0] is None:
                self.focus_new = True
            else:
                self.focus(line == b"edit")
        elif line in (b"blur", b"hide"):
            # A tiling WM can briefly collapse the panel while it places the
            # new window, before or after focus. An explicit blur cancels
            # activation, including when leaving the space or utility.
            self.resume = self.top if line == b"hide" and self.active else None
            if line == b"blur":
                self.focus_new = False
                if self.pending:
                    self.pending.activate = False
            self.blur()
            if line == b"hide":
                self.rect = None
                self.slot.unmap()
        else:
            self.rect = tuple(map(int, line.split()))
            self.show(activate=self.resume is not None and self.resume is self.top)
            self.resume = None
        self.x.flush()

    def close_child(self, win):
        try:
            if win.query_tree().parent == self.slot:
                win.send_event(event.ClientMessage(window=win, client_type=self.x.intern_atom("WM_PROTOCOLS"),
                    data=(32, [self.x.intern_atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0])))
        except error.BadWindow:
            pass

    def run(self):
        try:
            while self.running:
                self.events()
                if not self.running:
                    break
                self.begin()
                # Once the page is waiting behind a dialog, sleep until
                # the parent sends new geometry or an X11 event arrives.
                pending = self.pending
                poll = pending and (self.rect or not pending.window or not pending.requested.is_set())
                readable, _, _ = select.select([0, self.x], [], [], .01 if poll else None)
                if 0 in readable:
                    data = os.read(0, 8192)
                    if not data:
                        return
                    self.buffer += data
                    while b"\n" in self.buffer:
                        line, self.buffer = self.buffer.split(b"\n", 1)
                        self.control(line)
        finally:
            if self.pending:
                self.pending.finish(True)
            for win in self.windows:
                self.close_child(win)
            # Allow the browser to close normally before X11 remaps surviving
            # save-set members (e.g. windows prompting about unsaved edits).
            self.x.flush()
            deadline = time.monotonic() + 1
            while self.windows and time.monotonic() < deadline:
                if self.x.pending_events():
                    e = self.x.next_event()
                    if e.type == X.DestroyNotify and e.window in self.windows:
                        self.windows.remove(e.window)
                else:
                    select.select([self.x], [], [], .05)
            for win in self.windows:
                # If a close prompt needs the user, let the window manager
                # handle the surviving window after it rejoins the desktop.
                win.change_attributes(override_redirect=False)
            self.x.sync()
            self.x.close()


if __name__ == "__main__":
    try:
        Panel(int(sys.argv[1])).run()
    except Exception:
        sys.exit(5)
