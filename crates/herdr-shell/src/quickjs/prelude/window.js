const storage = (session) => ({
  get length() {
    return __storage_length(session);
  },
  key: (index) => {
    const at = Number(index);
    return Number.isInteger(at) && at >= 0 ? __storage_key(session, at) : null;
  },
  getItem: (key) => __storage_get(session, String(key)),
  setItem: (key, value) => __storage_set(session, String(key), String(value)),
  removeItem: (key) => __storage_remove(session, String(key)),
  clear: () => __storage_clear(session),
  flush: () => __storage_flush(session),
});

// Overlays are window-level, not view-level: `cx.notify()` re-renders this
// view, `window.open_dialog()` changes what the user is looking at. Grouped
// under `window` because that is where `gpui-component` puts them — the
// script API reads the same as the Rust it sits beside — and because it is
// somewhere to grow: `Window` in Rust also answers focus, size and
// appearance.
//
// A global rather than a module export. It names the window the
// script is already inside, which is not something a file opts into by
// importing it, and `window` is the one identifier every JavaScript author
// already reaches for. Nothing collides: this runtime has no DOM.
globalThis.window = {
  open_dialog: (build, options) => __open_dialog(contentView(build, "window.open_dialog"), options ?? undefined),
  close_dialog: () => __close_dialog(),
  close_all_dialogs: () => __close_all_dialogs(),
  has_active_dialog: () => __has_active_dialog(),

  open_sheet: (build) => __open_sheet(undefined, contentView(build, "window.open_sheet")),
  open_sheet_at: (placement, build) => __open_sheet(String(placement), contentView(build, "window.open_sheet_at")),
  close_sheet: () => __close_sheet(),
  has_active_sheet: () => __has_active_sheet(),

  push_toast: (options) => __push_toast(options),
  remove_toast: (id) => __remove_toast(String(id)),
  clear_toasts: () => __clear_toasts(),

  // The Web Storage API, where a browser keeps it. The two differ only in how
  // long they last: `localStorage` is a file the host placed, `sessionStorage`
  // is memory that goes with the process.
  localStorage: storage(false),
  sessionStorage: storage(true),

  // `Window::paint_path` in GPUI, so `window` here. It is the one element
  // constructor that is not a free function, and it is one because the thing
  // it mirrors is a method on the window rather than on the app.
  paint_path: paintPath,

  // What the window measures. All legal from `render`: a view that sizes
  // itself from the viewport, or spaces itself in rems, has to ask during
  // the pass that draws it.
  rem_size: () => __window_rem_size(),
  line_height: () => __window_line_height(),
  viewport_size: () => __window_viewport_size(),
  bounds: () => __window_bounds(),
  mouse_position: () => __window_mouse_position(),
  appearance: () => __window_appearance(),
  is_window_active: () => __window_is_active(),
  is_fullscreen: () => __window_is_fullscreen(),
  is_maximized: () => __window_is_maximized(),

  // What the window can be told. Refused from `render` for the reason
  // `cx.notify()` is: a frame that changes the window it is drawing into is
  // a frame arguing with itself.
  // `Window::dispatch_action` in GPUI, so `window` here — it walks the focus
  // path of *this* window. `cx.bind_keys` is the other half and is on `cx`
  // for the same reason: the keymap is `App`'s.
  dispatch_action: (action) => __dispatch_action(String(action)),

  set_rem_size: (size) => __window_set_rem_size(Number(size)),
  refresh: () => __window_refresh(),
  focus_next: () => __window_focus_next(),
  focus_prev: () => __window_focus_prev(),
  activate_window: () => __window_activate(),
  minimize_window: () => __window_minimize(),
  zoom_window: () => __window_zoom(),
  toggle_fullscreen: () => __window_toggle_fullscreen(),
};

globalThis.localStorage = globalThis.window.localStorage;
globalThis.sessionStorage = globalThis.window.sessionStorage;

let cachedThemeSource;
let cachedTheme;
let cachedThemeRevision = -1;
globalThis.__theme_dirty = true;
const refreshTheme = () => {
  const revision = __theme_revision();
  if (!globalThis.__theme_dirty && revision === cachedThemeRevision) return;
  const source = __theme_snapshot();
  if (source !== cachedThemeSource) {
    cachedThemeSource = source;
    cachedTheme = JSON.parse(source);
    Object.freeze(cachedTheme.colors);
    Object.freeze(cachedTheme.spacing);
    Object.freeze(cachedTheme.radius);
    Object.freeze(cachedTheme);
  }
  cachedThemeRevision = revision;
  globalThis.__theme_dirty = false;
};
globalThis.__prepare_theme = refreshTheme;
const currentTheme = () => {
  if (globalThis.__theme_dirty || cachedTheme === undefined) refreshTheme();
  return cachedTheme;
};
