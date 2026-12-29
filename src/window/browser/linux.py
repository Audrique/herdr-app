"""WebKit browser host. The only IPC is stdin (geometry/focus/shortcuts/navigation)
and a one-byte focus notification. No debugger, DOM bridge or input relay.
"""

import fcntl
import hashlib
import json
import os
from pathlib import Path
import stat
import subprocess
import sys
from urllib.parse import urlsplit


def web_url(text, complete=False):
    """The address field accepts bare hosts. Policy and handoff need absolute URLs."""
    if not text or len(text) > 16384 or any(c.isspace() or ord(c) < 32 or c == "\\" for c in text):
        return None
    try:
        if complete and "://" not in text:
            host = urlsplit("//" + text).hostname
            scheme = "http" if host in ("localhost", "127.0.0.1", "::1") else "https"
            text = scheme + "://" + text
        url = urlsplit(text)
        if url.scheme not in ("https", "http") or not url.hostname or "@" in url.netloc:
            return None
        if url.port == 0:
            return None
    except ValueError:
        return None
    return text


def profile(home):
    # Keep cookies outside the recursively watched app home. A different app
    # home (including the test harness) must get a different profile.
    base = os.environ.get("XDG_DATA_HOME") or os.path.expanduser("~/.local/share")
    if not os.path.isabs(base):
        raise ValueError("relative data home")
    name = hashlib.sha256(os.fsencode(os.path.realpath(home))).hexdigest()[:32]
    root = Path(base, "herdr-app", "browser", name)
    root.mkdir(mode=0o700, parents=True, exist_ok=True)
    fd = os.open(root, os.O_DIRECTORY | os.O_NOFOLLOW)
    info = os.fstat(fd)
    if info.st_uid != os.getuid() or stat.S_IMODE(info.st_mode) != 0o700:
        raise ValueError("profile is not private")
    fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    return root, fd


# Program names are fixed. Only a physical press in the toolbar opens a URL.
BROWSERS = {
    "system": ("default browser", "xdg-open"),
    "chrome": ("Google Chrome", "google-chrome"),
    "chromium": ("Chromium", "chromium"),
    "firefox": ("Firefox", "firefox"),
    "brave": ("Brave", "brave-browser"),
    "edge": ("Microsoft Edge", "microsoft-edge"),
}

STYLE = b"""
#surface, #start { background: #17191d; color: #eeeeef; }
#bar { border-bottom: 1px solid #36383e; padding: 6px; }
#bar button, #notice button, #find button {
  min-height: 28px; min-width: 24px; padding: 0 2px; margin: 0;
  color: #eeeeef; background: transparent; border: 0; border-radius: 6px;
  box-shadow: none; text-shadow: none; font-size: 16px;
}
#bar button:disabled { color: #75777d; }
#bar button:hover, #notice button:hover, #find button:hover { background: #36383e; }
#bar entry, #find entry {
  border-radius: 7px; color: #eeeeef; background: #292b30; border: 1px solid #42454b;
  min-height: 28px; padding: 0 7px; box-shadow: none; font-size: 12px;
}
#bar entry:focus, #find entry:focus { border-color: #96b2d7; }
#bar entry image { color: #e8ba74; }
#bar entry progress { background: #96b2d7; }
#notice, #find { padding: 6px; background: #292b30; }
#notice button, #find button { font-size: 12px; color: #96b2d7; padding: 0 6px; }
#surface label { color: #b7bac2; font-size: 12px; }
#surface #title { font-size: 16px; font-weight: bold; color: #eeeeef; }
"""


class Browser:
    def __init__(self, parent, root, external, status):
        self.status = status
        self.external = BROWSERS[external]
        self.buffer = b""
        self.focus_on_show = False
        self.clearing = False
        self.display = display.Display()
        self.parent = self.display.create_resource_object("window", parent)
        self.manager = WK.WebsiteDataManager(
            base_data_directory=str(root / "data"), base_cache_directory=str(root / "cache")
        )
        self.manager.set_persistent_credential_storage_enabled(False)
        self.manager.get_cookie_manager().set_persistent_storage(
            str(root / "cookies.sqlite"), WK.CookiePersistentStorage.SQLITE
        )
        self.context = WK.WebContext.new_with_website_data_manager(self.manager)
        self.context.set_sandbox_enabled(True)
        if not self.context.get_sandbox_enabled() or self.manager.get_persistent_credential_storage_enabled():
            sys.exit(4)
        self.context.connect("download-started", self.cancel_download)

        # Realize unmapped, then reparent before the first map. With no
        # managed toplevel, there is no window-manager placement race.
        self.window = Gtk.Window()
        self.window.set_name("surface")
        self.window.set_title("Herdr Browser")
        self.window.set_decorated(False)
        self.window.set_focus_on_map(False)
        self.window.set_default_size(360, 480)
        self.window.connect("destroy", lambda *_: Gtk.main_quit())
        self.owns_keys = False
        self.window.connect("focus-in-event", self.focused)
        self.window.connect("focus-out-event", self.focused)
        self.window.realize()
        native = self.window.get_window()
        native.set_override_redirect(True)
        native.get_display().sync()
        self.child = self.display.create_resource_object("window", native.get_xid())
        self.child.reparent(self.parent, 0, 0)
        self.display.sync()
        self.listen(False)

        # Capture a click before WebKit consumes it. Keyboard input is
        # delivered by X directly to GTK, including IME and key releases.
        self.press = Gtk.GestureMultiPress.new(self.window)
        self.press.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
        self.press.set_button(0)
        self.press.connect("pressed", lambda *_: self.take_keyboard())

        css = Gtk.CssProvider()
        css.load_from_data(STYLE)
        Gtk.StyleContext.add_provider_for_screen(
            self.window.get_screen(), css, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
        )
        self.body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        self.window.add(self.body)
        self.bar = Gtk.Box(spacing=2)
        self.bar.set_name("bar")
        self.body.pack_start(self.bar, False, False, 0)
        self.compact_controls = Gtk.Box(spacing=2)
        self.compact_controls.set_name("bar")
        self.compact_controls.set_homogeneous(True)
        self.body.pack_start(self.compact_controls, False, False, 0)
        self.back = self.button(self.bar, "←", "Back", lambda: self.web.go_back())
        self.forward = self.button(self.bar, "→", "Forward", lambda: self.web.go_forward())
        self.reload = self.button(self.bar, "↻", "Reload", self.reload_or_stop)
        self.address = Gtk.Entry()
        self.address.set_width_chars(4)
        self.address.set_placeholder_text("Enter a web address")
        self.address.set_input_purpose(Gtk.InputPurpose.URL)
        self.address.connect("key-press-event", self.field_key)
        self.address.connect("focus-out-event", self.restore_address)
        self.address.connect("changed", lambda *_: self.open.set_sensitive(self.can_handoff()))
        self.bar.pack_start(self.address, True, True, 2)
        self.open = self.button(self.bar, "", "Open in " + self.external[0], self.handoff)
        self.open.set_image(Gtk.Image.new_from_icon_name("window-new-symbolic", Gtk.IconSize.MENU))
        self.open.set_always_show_image(True)
        self.more = self.button(self.bar, "⋯", "Clear browsing data", self.confirm_clear)
        self.notice = Gtk.Box(spacing=4)
        self.notice.set_name("notice")
        self.body.pack_start(self.notice, False, False, 0)
        self.message = self.label("", self.notice)
        self.confirm = self.button(self.notice, "Clear", "Clear site data and sign out", self.clear)
        self.button(self.notice, "×", "Dismiss", self.notice.hide)
        self.find = Gtk.Box(spacing=3)
        self.find.set_name("find")
        self.body.pack_start(self.find, False, False, 0)
        self.search = Gtk.SearchEntry()
        self.search.set_width_chars(4)
        self.search.set_placeholder_text("Find on page")
        self.search.connect("search-changed", self.search_changed)
        self.search.connect("key-press-event", self.field_key)
        self.find.pack_start(self.search, True, True, 0)
        self.matches = self.label("", self.find)
        self.button(self.find, "↑", "Previous match", lambda: self.finder.search_previous())
        self.button(self.find, "↓", "Next match", lambda: self.finder.search_next())
        self.button(self.find, "×", "Close Find", self.finish_search)
        self.stack = Gtk.Stack()
        self.stack.set_homogeneous(False)
        self.body.pack_start(self.stack, True, True, 0)
        start = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        start.set_name("start")
        start.set_valign(Gtk.Align.CENTER)
        start.set_border_width(18)
        self.label("Browse with Herdr", start).set_name("title")
        self.label("Sign-ins stay in this Herdr profile until they expire or you clear site data.", start)
        self.instructions = self.label("Open externally with " + self.external[0], start)
        self.group = None
        self.shortcuts = {}
        self.stack.add_named(start, "start")
        self.new_page()
        self.body.show_all()
        self.compact_controls.hide()
        self.notice.hide()
        self.find.hide()
        self.stack.set_visible_child_name("start")
        GLib.unix_fd_add_full(GLib.PRIORITY_DEFAULT, 0, GLib.IO_IN | GLib.IO_HUP | GLib.IO_ERR, self.control)

    @staticmethod
    def shortcut(key):
        # Only named keys and modifier bits reach the GTK adapter.
        name = key["key"]
        names = {
            "enter": "Return", "escape": "Escape", "backspace": "BackSpace",
            "pageup": "Page_Up", "pagedown": "Page_Down", "space": "space",
        }
        sym = (Gdk.unicode_to_keyval(ord(name)) if len(name) == 1
               else Gdk.keyval_from_name(names.get(name, name.capitalize())))
        mods = Gdk.ModifierType(0)
        for field, mask in (
            ("ctrl", Gdk.ModifierType.CONTROL_MASK), ("alt", Gdk.ModifierType.MOD1_MASK),
            ("shift", Gdk.ModifierType.SHIFT_MASK), ("super", Gdk.ModifierType.SUPER_MASK),
        ):
            if key[field]:
                mods |= mask
        return sym, mods

    def hint(self, action, label):
        keys = self.shortcuts.get(action)
        return label + " · " + keys[0]["label"] if keys else label

    def set_shortcuts(self, shortcuts):
        if self.group is not None:
            self.window.remove_accel_group(self.group)
        self.shortcuts = shortcuts
        group = self.group = Gtk.AccelGroup()
        self.window.add_accel_group(group)
        actions = {
            "address": self.select_address, "reload": self.reload_or_stop,
            "search": self.show_search, "back": lambda: self.web.go_back(),
            "forward": lambda: self.web.go_forward(), "leave": self.leave,
            "close": Gtk.main_quit,
        }
        for name, action in actions.items():
            for key in shortcuts.get(name, []):
                group.connect(*self.shortcut(key), Gtk.AccelFlags.VISIBLE, self.accelerator(action))
        for key in shortcuts.get("cancel", []):
            group.connect(*self.shortcut(key), Gtk.AccelFlags.VISIBLE, self.escape)
        self.back.set_tooltip_text(self.hint("back", "Back"))
        self.forward.set_tooltip_text(self.hint("forward", "Forward"))
        self.reload.set_tooltip_text("Stop loading" if self.web.is_loading() else self.hint("reload", "Reload"))
        intro = [shortcuts[name][0]["label"] + text for name, text in
                 (("address", " for the address"), ("search", " to find")) if shortcuts.get(name)]
        self.instructions.set_text((" · ".join(intro) + "\n" if intro else "") + "Open externally with " + self.external[0])

    def field_key(self, widget, event):
        # Never claim a page's own submission or editing keys. Native
        # entries have a separate focus scope inside the browser toolbar.
        sym = Gdk.keyval_to_lower(event.keyval)
        mods = event.state & Gtk.accelerator_get_default_mod_mask()
        if sym == Gdk.KEY_KP_Enter:
            sym = Gdk.KEY_Return
        elif sym == Gdk.KEY_ISO_Left_Tab:
            sym = Gdk.KEY_Tab
            mods |= Gdk.ModifierType.SHIFT_MASK

        def pressed(action):
            return any((sym, mods) == self.shortcut(key) for key in self.shortcuts.get(action, []))

        if pressed("cancel"):
            return self.escape()
        if pressed("submit"):
            if widget == self.address:
                self.navigate(widget)
            else:
                self.finder.search_next()
            return True
        if widget == self.search and pressed("shift-submit"):
            self.finder.search_previous()
            return True
        return False

    @staticmethod
    def button(row, text, tip, action):
        button = Gtk.Button(label=text)
        button.set_tooltip_text(tip)
        button.get_accessible().set_name(tip)
        button.connect("clicked", lambda *_: action())
        row.pack_start(button, False, False, 0)
        return button

    @staticmethod
    def label(text, row):
        label = Gtk.Label(label=text)
        label.set_line_wrap(True)
        label.set_max_width_chars(38)
        label.set_justify(Gtk.Justification.CENTER)
        row.pack_start(label, True, True, 0)
        return label

    def accelerator(self, action):
        def activate(*_):
            if self.clearing:
                return True
            # Give WebKit one frame to process the pending modifier event.
            # Moving keyboard focus during the accelerator can consume the
            # next character in a form after closing Find (WebKitGTK 4.1).
            if self.web.has_focus() and action in (self.select_address, self.show_search, self.blur):
                def transfer():
                    if self.owns_keys and self.web.has_focus() and not self.clearing:
                        action()
                    return False
                GLib.timeout_add(16, transfer)
            else:
                action()
            return True
        return activate

    def listen(self, active):
        # With the parent focused X11 still routes keys to a descendant
        # under the pointer. Relinquish BOTH the event mask and propagation
        # barrier on blur, before a user types in the terminal again.
        native = self.window.get_window()
        keys = Gdk.EventMask.KEY_PRESS_MASK | Gdk.EventMask.KEY_RELEASE_MASK
        mask = native.get_events()
        native.set_events(Gdk.EventMask(mask | keys if active else mask & ~keys))
        native.get_display().sync()
        self.child.change_attributes(
            do_not_propagate_mask=(X.KeyPressMask | X.KeyReleaseMask) if active else 0
        )
        self.display.sync()

    def focused(self, *_):
        # GTK also reports pointer and transient grab focus. Only a genuine
        # X keyboard handoff changes the utility's typing indicator.
        active = self.display.get_input_focus().focus == self.child
        if self.owns_keys != active:
            self.owns_keys = active
            self.listen(active)
            os.write(self.status, b"+" if active else b"-")
        return False

    def take_keyboard(self):
        if self.child.get_attributes().map_state == X.IsViewable:
            self.listen(True)
            self.child.set_input_focus(X.RevertToParent, X.CurrentTime)
            self.display.sync()
            self.focused()

    def leave(self):
        os.write(self.status, b"~")
        self.blur()

    def blur(self):
        if self.display.get_input_focus().focus == self.child:
            self.parent.set_input_focus(X.RevertToParent, X.CurrentTime)
            self.display.sync()
            self.focused()

    def layout_toolbar(self, width):
        # Move the controls, never the active editor. A narrow pane still
        # needs enough room to check the host before entering credentials.
        compact = width < 310
        if compact == self.compact_controls.get_visible():
            return
        target = self.compact_controls if compact else self.bar
        for button in (self.back, self.forward, self.reload, self.open, self.more):
            button.get_parent().remove(button)
            target.pack_start(button, compact, True, 0)
        if not compact:
            self.bar.reorder_child(self.address, 3)
        self.compact_controls.set_visible(compact)

    def control(self, fd, condition, *_):
        chunk = os.read(fd, 4096)
        if not chunk:
            self.blur()
            Gtk.main_quit()
            return False
        self.buffer += chunk
        while b"\n" in self.buffer:
            line, self.buffer = self.buffer.split(b"\n", 1)
            if line == b"blur":
                self.focus_on_show = False
                self.blur()
            elif line.startswith(b"keys "):
                self.set_shortcuts(json.loads(line[5:]))
            elif line == b"edit":
                self.select_address()
                self.take_keyboard()
            elif line.startswith(b"open ") and not self.clearing:
                target = web_url(line[5:].decode())
                if target:
                    self.focus_on_show = not self.window.get_visible()
                    self.address.set_text(target)
                    self.navigate(None)
            elif line == b"focus":
                if not self.window.get_visible():
                    self.focus_on_show = True
                elif self.display.get_input_focus().focus == self.parent:
                    self.take_keyboard()
            elif line == b"hide":
                self.blur()
                self.window.hide()
            else:
                x, y, width, height = map(int, line.split())
                # GTK may ask for more space than the slot (e.g. a wrapped
                # notice under a large system font). Clip the child itself.
                if self.display.has_extension("SHAPE"):
                    self.child.shape_rectangles(
                        shape.SO.Set, shape.SK.Bounding, X.Unsorted, 0, 0, [(0, 0, width, height)]
                    )
                self.layout_toolbar(width)
                self.window.resize(width, height)
                self.window.show()
                self.window.get_display().sync()
                self.child.configure(x=x, y=y, width=width, height=height)
                self.display.sync()
                if self.focus_on_show:
                    self.focus_on_show = False
                    if not self.address.get_text():
                        self.select_address()
                    if self.display.get_input_focus().focus == self.parent:
                        self.take_keyboard()
        return True

    def new_page(self):
        self.committed = None
        self.retry = None
        self.pending = False
        self.web = WK.WebView.new_with_context(self.context)
        self.finder = self.web.get_find_controller()
        self.finder.connect("found-text", lambda _, count: self.matches.set_text(str(count)))
        self.finder.connect("failed-to-find-text", lambda *_: self.matches.set_text("0"))
        options = self.web.get_settings()
        options.set_enable_developer_extras(False)
        options.set_enable_write_console_messages_to_stdout(False)
        options.set_javascript_can_access_clipboard(False)
        options.set_javascript_can_open_windows_automatically(False)
        options.set_enable_fullscreen(False)
        self.web.connect("decide-policy", self.policy)
        self.web.connect("load-changed", self.loaded)
        self.web.connect("load-failed", self.failed)
        self.web.connect("web-process-terminated", lambda *_: self.warn("The page stopped. Reload to try again."))
        self.web.connect("permission-request", self.deny)
        self.web.connect("run-file-chooser", self.cancel)
        self.web.connect("authenticate", self.cancel)
        self.web.connect("context-menu", lambda *_: True)
        for prop in ("is-loading", "estimated-load-progress"):
            self.web.connect("notify::" + prop, self.update)
        self.web.connect("notify::uri", self.uri_changed)
        self.stack.add_named(self.web, "page")
        self.web.show()
        self.address.set_text("")
        self.update()

    def show_search(self):
        if self.committed:
            self.find.show()
            self.search.grab_focus()
            self.search.select_region(0, -1)
            self.search_changed()

    def search_changed(self, *_):
        if self.clearing or not self.find.get_visible():
            return
        text = self.search.get_text()
        self.matches.set_text("")
        if text:
            self.finder.search(text, WK.FindOptions.CASE_INSENSITIVE | WK.FindOptions.WRAP_AROUND, 1000)
        else:
            self.finder.search_finish()

    def finish_search(self, *_):
        self.find.hide()
        self.finder.search_finish()
        self.web.grab_focus()

    def escape(self, *_):
        if self.find.get_visible():
            self.finish_search()
        elif self.notice.get_visible():
            self.notice.hide()
        elif self.address.has_focus():
            self.restore_address()
            self.web.grab_focus()
        else:
            return False
        return True

    def cancel_download(self, _, download):
        download.cancel()
        self.warn("Downloads are disabled. Open this site in your " + self.external[0] + ".")

    def deny(self, _, request):
        request.deny()
        self.warn("This permission requires an external browser.")
        return True

    def cancel(self, _, request):
        request.cancel()
        self.warn("Use your external browser for file selection or HTTP authentication.")
        return True

    def policy(self, view, decision, kind):
        if kind == WK.PolicyDecisionType.RESPONSE:
            return False
        action = decision.get_navigation_action()
        url = web_url(action.get_request().get_uri())
        if not url:
            decision.ignore()
            return True
        if kind == WK.PolicyDecisionType.NEW_WINDOW_ACTION:
            decision.ignore()
            if action.is_user_gesture():
                view.load_uri(url)
            return True
        return False

    def failed(self, _, stage, uri, error):
        if not error.matches(WK.network_error_quark(), WK.NetworkError.CANCELLED):
            # Never display a failed destination above a previous site's
            # live login form or open it in a different browser by mistake.
            self.stack.set_visible_child_name("start")
            self.committed = None
            self.retry = web_url(uri)
            self.warn("Couldn’t load this page. Check the address or reload to retry.")
        self.pending = False
        self.update()
        return True

    def loaded(self, _, stage):
        if stage == WK.LoadEvent.STARTED:
            self.pending = True
            self.retry = None
            self.notice.hide()
            if self.find.get_visible():
                self.finish_search()
        elif stage == WK.LoadEvent.COMMITTED:
            self.pending = False
            self.committed = web_url(self.web.get_uri())
            self.stack.set_visible_child_name("page")
        self.update()

    def uri_changed(self, *_):
        # A same-document change (including pushState) can change the
        # path without a load. Wait for COMMITTED when the origin changes.
        url = web_url(self.web.get_uri())
        if url and self.committed and not self.pending:
            if urlsplit(url)[:2] == urlsplit(self.committed)[:2]:
                self.committed = url
        self.update()

    def can_handoff(self):
        return bool(self.committed and not self.pending
                    and self.committed == self.web.get_uri() == self.address.get_text())

    def restore_address(self, *_):
        url = self.committed or self.retry or ""
        if self.address.get_text() != url:
            self.address.set_text(url)
        self.address.set_position(0)
        insecure = url.lower().startswith("http://")
        self.address.set_icon_from_icon_name(
            Gtk.EntryIconPosition.PRIMARY, "dialog-warning-symbolic" if insecure else None
        )
        self.address.set_icon_tooltip_text(
            Gtk.EntryIconPosition.PRIMARY, "Unencrypted HTTP connection" if insecure else None
        )
        return False

    def update(self, *_):
        if not self.address.has_focus():
            self.restore_address()
        loading = self.web.is_loading()
        self.address.set_progress_fraction(self.web.get_estimated_load_progress() if loading else 0)
        self.reload.set_label("×" if loading else "↻")
        self.reload.set_tooltip_text("Stop loading" if loading else self.hint("reload", "Reload"))
        self.back.set_sensitive(self.web.can_go_back())
        self.forward.set_sensitive(self.web.can_go_forward())
        self.reload.set_sensitive(bool(loading or self.committed or self.retry))
        self.open.set_sensitive(self.can_handoff())

    def select_address(self):
        self.address.grab_focus()
        self.address.select_region(0, -1)

    def navigate(self, _):
        url = web_url(self.address.get_text().strip(), complete=True)
        if not url:
            self.warn("Enter an HTTP or HTTPS address without credentials.")
            return
        self.notice.hide()
        self.stack.set_visible_child_name("page")
        self.web.grab_focus()
        self.web.load_uri(url)

    def reload_or_stop(self):
        if self.web.is_loading():
            self.web.stop_loading()
        elif self.retry:
            self.web.load_uri(self.retry)
        elif self.web.get_uri():
            self.notice.hide()
            self.web.reload()

    def warn(self, message):
        self.message.set_text(message)
        self.confirm.hide()
        self.notice.show()

    def confirm_clear(self):
        self.warn("Clear all site data and sign out of this Herdr profile?")
        self.confirm.show()

    def clear(self):
        self.clearing = True
        self.finish_search()
        self.search.set_text("")
        self.body.set_sensitive(False)
        self.warn("Clearing browsing data…")
        self.stack.set_visible_child_name("start")
        # No page or back/forward cache should be able to restore a session
        # while WebKit removes its data.
        self.web.stop_loading()
        self.web.destroy()
        self.manager.clear(WK.WebsiteDataTypes.ALL, 0, None, self.cleared)

    def cleared(self, manager, result):
        try:
            ok = manager.clear_finish(result)
        except GLib.Error:
            ok = False
        self.new_page()
        self.body.set_sensitive(True)
        self.clearing = False
        self.warn("Site data cleared." if ok else "Couldn’t clear all site data. Try again.")
        self.select_address()

    def handoff(self):
        if not self.can_handoff():
            return
        label, program = self.external
        try:
            proc = subprocess.Popen(
                [program, self.committed], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL, start_new_session=True,
            )
        except OSError:
            self.warn("Couldn’t start " + label + ". Check browser_external in settings.json.")
            return

        def finished(pid, status):
            proc.returncode = os.waitstatus_to_exitcode(status)
            if proc.returncode:
                self.warn("Couldn’t open this page in " + label + ".")
        GLib.child_watch_add(GLib.PRIORITY_DEFAULT, proc.pid, finished)


if __name__ == "__main__":
    os.umask(0o077)
    status = os.dup(1)
    # GTK, WebKit and child diagnostics must never become IPC or app logs.
    with open(os.devnull, "wb") as null:
        os.dup2(null.fileno(), 1)
    try:
        from Xlib import X, display
        from Xlib.ext import shape
        import gi
        gi.require_version("Gtk", "3.0")
        gi.require_version("Gdk", "3.0")
        gi.require_version("GdkX11", "3.0")
        gi.require_version("WebKit2", "4.1")
        from gi.repository import Gdk, GdkX11, GLib, Gtk, WebKit2 as WK
    except (ImportError, ValueError):
        sys.exit(2)
    try:
        directory, lock = profile(sys.argv[2])
    except (OSError, ValueError):
        sys.exit(3)
    browser = Browser(int(sys.argv[1]), directory, sys.argv[3], status)
    Gtk.main()
    browser.web.stop_loading()
