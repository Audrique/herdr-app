methods.scroll_size = function (width, height) {
  __apply(this.__id, "scroll_size", [
    finiteNonNegative(width, "scroll_size width"),
    finiteNonNegative(height, "scroll_size height"),
  ]);
  return this;
};
const delay = (name) =>
  function (ms) {
    __apply(this.__id, name, [finiteDuration(ms, name)]);
    return this;
  };

methods.open_delay = delay("open_delay");
methods.close_delay = delay("close_delay");

// Two arguments rather than a range literal, which JavaScript has no spelling
// for. The floor is required — a panel always has one, and base's own is
// 100px — while the ceiling is optional, because most panels have none.
methods.size_range = function (min, max) {
  const args = [finiteNonNegative(min, "size_range min")];
  if (max !== undefined && max !== null) {
    args.push(finiteNonNegative(max, "size_range max"));
  }
  __apply(this.__id, "size_range", args);
  return this;
};

// `size` and `visible` on a resizable panel are base's own inherent builders
// — the initial size along the group's axis, and whether the panel is drawn —
// and in Rust each shadows the `Styled` method of the same name for that one
// type. Own properties on the panel object shadow the shared prototype by the
// same mechanism, so a script writes what the Rust writes and `.size(200)`
// still means width-and-height, `.visible()` still means `visibility`,
// everywhere else.
const resizablePanel = () => {
  const object = element(__resizable_panel());
  object.size = function (pixels) {
    __apply(this.__id, "panel_size", [finiteNonNegative(pixels, "resizable_panel size")]);
    return this;
  };
  object.visible = function (value) {
    __apply(this.__id, "panel_visible", [Boolean(value)]);
    return this;
  };
  return object;
};
