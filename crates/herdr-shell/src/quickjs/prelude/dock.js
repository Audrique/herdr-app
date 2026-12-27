const dockPlacement = (value, api) => {
  const name = String(value ?? "center");
  if (!["center", "left", "right", "bottom"].includes(name)) {
    throw new TypeError(api + ' expects "center", "left", "right" or "bottom"');
  }
  return name;
};

const wholeAt = (value, api) => {
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new TypeError(api + " expects a whole, non-negative position");
  }
  return value;
};

const finiteDockNumber = (value, api) => {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new TypeError(api + " expects a finite number");
  }
  return value;
};

const nonNegativeDockNumber = (value, api) => {
  const number = finiteDockNumber(value, api);
  if (number < 0) throw new RangeError(api + " expects a non-negative number");
  return number;
};

const dockBounds = (value) => {
  const api = "add_panel(view, options) bounds";
  if (value === undefined || value === null) return null;
  if (typeof value !== "object") throw new TypeError(api + " expects an object");
  return {
    x: finiteDockNumber(value.x, api + ".x"),
    y: finiteDockNumber(value.y, api + ".y"),
    width: nonNegativeDockNumber(value.width, api + ".width"),
    height: nonNegativeDockNumber(value.height, api + ".height"),
  };
};

// Every chrome handler is given base's own state for one container, with the
// area it belongs to added on this side — the commands need it, and this side
// already knows it, so it never has to cross.
const dockTarget = (value, api) => {
  const handle = value?.__dock;
  if (typeof handle !== "number") {
    throw new TypeError(api + " expects the group or dock your chrome handler was given as its first argument");
  }
  return handle;
};

const groupNode = (group, api) => {
  if (typeof group?.node !== "number") {
    throw new TypeError(api + " expects a tab group, which is what tab_bar and empty_group are given");
  }
  return group.node;
};

// Commands, not callbacks. A chrome handler runs once per frame for as long
// as the dock is on screen, so a handler registered inside one would pile up
// exactly the way a virtual list's row handlers would. A command carries no
// script value at all: it names a container and what to ask it, and base does
// the rest.
methods.select_tab = function (group, index) {
  const api = "select_tab(group, index)";
  __apply(this.__id, "select_tab", [dockTarget(group, api), groupNode(group, api), wholeAt(index, api)]);
  return this;
};
methods.close_panel = function (group, panel) {
  const api = "close_panel(group, panel_id)";
  __apply(this.__id, "close_panel", [dockTarget(group, api), groupNode(group, api), Number(panel)]);
  return this;
};
methods.toggle_zoom = function (group) {
  const api = "toggle_zoom(group)";
  __apply(this.__id, "toggle_zoom", [dockTarget(group, api), groupNode(group, api)]);
  return this;
};
methods.drag_paths = function (paths, options = {}) {
  if (
    !Array.isArray(paths) ||
    paths.length === 0 ||
    paths.some((p) => typeof p !== "string" || !p || p.includes("\0"))
  ) {
    throw new TypeError("drag_paths(paths, options) expects non-empty paths without NUL characters");
  }
  const on = options.on ?? null;
  if (on !== null && (typeof on !== "string" || !on)) {
    throw new TypeError("drag_paths options.on must be a machine name or null");
  }
  __apply(this.__id, "drag_paths", [JSON.stringify({ paths, on })]);
  return this;
};
methods.drag_tab = function (group, index) {
  const api = "drag_tab(group, index)";
  __apply(this.__id, "drag_tab", [dockTarget(group, api), groupNode(group, api), wholeAt(index, api)]);
  return this;
};
// The one command with an optional argument: a tab bar that names no slot
// means "append", which is what a drop past the last tab is.
methods.drop_tab = function (group, index) {
  const api = "drop_tab(group, index)";
  const at = index === undefined || index === null ? null : wholeAt(index, api);
  __apply(this.__id, "drop_tab", [dockTarget(group, api), groupNode(group, api), at]);
  return this;
};
methods.toggle_dock = function (dock) {
  const api = "toggle_dock(dock)";
  __apply(this.__id, "toggle_dock", [dockTarget(dock, api), dockPlacement(dock?.placement, api)]);
  return this;
};
methods.resize_dock = function (dock) {
  const api = "resize_dock(dock)";
  __apply(this.__id, "resize_dock", [dockTarget(dock, api), dockPlacement(dock?.placement, api)]);
  return this;
};
const DOCK_CHROME = ["tab_bar", "empty_group", "drop_indicator", "dock"];

// The four hooks are own properties of the one element that has them, rather
// than prototype methods: every other element in the tree would otherwise
// carry a `dock` and a `tab_bar` that mean nothing on it.
const dockAreaElement = (area) => {
  const handle = area?.__dock;
  if (typeof handle !== "number") {
    throw new TypeError("dock_area(area) expects a DockArea from DockArea.new(id)");
  }
  const object = element(__dock_area_element(handle));
  for (const hook of DOCK_CHROME) {
    object[hook] = function (handler) {
      if (typeof handler !== "function") {
        throw new TypeError(hook + "(handler) expects a function returning an element");
      }
      __apply(this.__id, hook, [
        (payload, cx) => {
          payload.__dock = handle;
          return handler(payload, cx);
        },
      ]);
      return this;
    };
  }
  return object;
};

const dockArea = (handle) => ({
  __dock: handle,
  __handle: handle,
  add_panel: (view, options) => {
    if (typeof view?.__handle !== "number" || !view.__entity) {
      throw new TypeError(
        "add_panel(view, options) expects a view from cx.new(Class): a panel's body is a view, not an element",
      );
    }
    const settings = options ?? {};
    if (typeof settings.name !== "string" || settings.name.length === 0) {
      throw new TypeError(
        "add_panel(view, options) needs a name: it is what the panel is filed under in a saved layout, and what register_panel finds it again by",
      );
    }
    // No id comes back: the view is still being constructed when this is
    // called, so the panel it will hold does not exist yet. `panels()` names
    // every panel once the call that added them has returned.
    __dock_add_panel(handle, view.__handle, {
      name: settings.name,
      placement: dockPlacement(settings.placement, "add_panel placement"),
      size:
        settings.size === undefined || settings.size === null
          ? null
          : nonNegativeDockNumber(settings.size, "add_panel(view, options) size"),
      bounds: dockBounds(settings.bounds),
      closable: settings.closable === undefined ? true : Boolean(settings.closable),
      zoomable: settings.zoomable === undefined ? true : Boolean(settings.zoomable),
      visible: settings.visible === undefined ? true : Boolean(settings.visible),
    });
  },
  remove_panel: (id) => __dock_remove_panel(handle, wholeAt(id, "remove_panel(id)")),
  panels: () => JSON.parse(__dock_panels(handle)),
  // The layout as plain data, and back. `load` takes effect once this call
  // has returned: rebuilding a panel constructs a view, and a view cannot be
  // constructed while script is running.
  dump: () => JSON.parse(__dock_dump(handle)),
  load: (state) => __dock_load(handle, state),
  has_dock: (placement) => __dock_has(handle, dockPlacement(placement, "has_dock(placement)")),
  is_dock_open: (placement) => __dock_is_open(handle, dockPlacement(placement, "is_dock_open(placement)")),
  toggle_dock: (placement) => __dock_toggle(handle, dockPlacement(placement, "toggle_dock(placement)")),
  remove_dock: (placement) => __dock_remove(handle, dockPlacement(placement, "remove_dock(placement)")),
  dock_size: (placement) => __dock_size(handle, dockPlacement(placement, "dock_size(placement)")),
  set_dock_size: (placement, size) =>
    __dock_set_size(
      handle,
      dockPlacement(placement, "set_dock_size(placement, size)"),
      nonNegativeDockNumber(size, "set_dock_size(placement, size)"),
    ),
  set_dock_collapsible: (placement, collapsible) =>
    __dock_set_collapsible(
      handle,
      dockPlacement(placement, "set_dock_collapsible(placement, collapsible)"),
      Boolean(collapsible),
    ),
  is_locked: () => __dock_is_locked(handle),
  set_locked: (locked) => __dock_set_locked(handle, Boolean(locked)),
  is_zoomed: () => __dock_is_zoomed(handle),
  zoom_out: () => __dock_zoom_out(handle),
  on: (event, handler) => __dock_on(handle, String(event), handler),
  release: () => __dock_release(handle),
});
