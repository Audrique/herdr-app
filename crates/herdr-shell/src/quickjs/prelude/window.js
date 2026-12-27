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

  // A mounted copy keeps its session across hot reloads. Only localStorage reaches disk.
  localStorage: storage(false),
  sessionStorage: storage(true),

  paint_path: paintPath,

  // Measurements are available during render.
  rem_size: () => __window_rem_size(),
  line_height: () => __window_line_height(),
  viewport_size: () => __window_viewport_size(),
  bounds: () => __window_bounds(),
  mouse_position: () => __window_mouse_position(),
  appearance: () => __window_appearance(),
  is_window_active: () => __window_is_active(),
  is_fullscreen: () => __window_is_fullscreen(),
  is_maximized: () => __window_is_maximized(),

  // Commands run in events and tasks. Action dispatch follows this window's focus path.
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

const freezeTheme = (value) => {
  if (value !== null && typeof value === "object") {
    for (const token of Object.values(value)) freezeTheme(token);
    Object.freeze(value);
  }
  return value;
};

let cachedThemeSource;
let cachedTheme;
let cachedThemeRevision = -1;
globalThis.__theme_dirty = true;
const refreshTheme = () => {
  const revision = __theme_revision();
  if (!globalThis.__theme_dirty && revision === cachedThemeRevision) return;
  const source = __theme_snapshot();
  if (source !== cachedThemeSource) {
    cachedTheme = freezeTheme(JSON.parse(source));
    cachedThemeSource = source;
  }
  cachedThemeRevision = revision;
  globalThis.__theme_dirty = false;
};
globalThis.__prepare_theme = refreshTheme;
const currentTheme = () => {
  if (globalThis.__theme_dirty || cachedTheme === undefined) refreshTheme();
  return cachedTheme;
};
