const methods = {};

// Only retry failed calls with the Proxy. Using it for every description
// made a 443-node render about 30% slower.
const diagnostic = new Proxy(methods, {
  get(target, name, receiver) {
    const found = Reflect.get(target, name, receiver);
    if (found !== undefined) return found;
    if (typeof name !== "string" || name.startsWith("__")) return undefined;
    return () => __unknown(name);
  },
});

globalThis.__diagnostics = false;

const element = (id) => {
  const object = Object.create(globalThis.__diagnostics ? diagnostic : methods);
  object.__id = id;
  return object;
};

const define = (name) => {
  methods[name] = function (...args) {
    __apply(this.__id, name, args);
    return this;
  };
};

// Capture style indices once so each frame can skip name lookup and rest arrays.
const defineNullaryStyle = (name, index) => {
  methods[name] = function () {
    __applyNullaryStyle(this.__id, index);
    return this;
  };
};
const defineParamStyle = (name, index) => {
  methods[name] = function (value) {
    __applyParamStyle(this.__id, index, value);
    return this;
  };
};

for (let i = 0; i < __nullaryStyles.length; i += 1) {
  defineNullaryStyle(__nullaryStyles[i], __nullaryStyleIndexes[i]);
}
for (let i = 0; i < __paramStyles.length; i += 1) {
  defineParamStyle(__paramStyles[i], i);
}
for (const name of __behaviorNames) define(name);

const childId = (child) => {
  const id = child?.__id;
  if (id !== undefined) return id;
  // A string is an element. GPUI implements `IntoElement` for `&str`,
  // `String` and `SharedString`, so `.child("hello")` is how text is written
  // there, and the style comes from the element holding it.
  const kind = typeof child;
  if (kind === "string" || kind === "number" || kind === "boolean") {
    return __text(String(child));
  }
  // A template's sentinel, reached only while a template body is running.
  // Checked after elements and strings so the ordinary description pays
  // nothing for it.
  if (child?.__slot !== undefined) return __text_slot(child.__slot);
  if (child?.__entity) return __child_view(child.__handle);
  throw new TypeError("child(value) expects an element, a string, or an entity from cx.new(Class, props)");
};
methods.child = function (child) {
  __attach(this.__id, childId(child));
  return this;
};
methods.children = function (list) {
  for (const child of list) __attach(this.__id, childId(child));
  return this;
};
// A named slot. The element is consumed exactly as `child` consumes one, so
// it cannot also be added to the tree — which is the point: the component
// renders it somewhere of its own, or not at all.
const slot = (name) =>
  function (element) {
    __apply(this.__id, name, [element.__id]);
    return this;
  };

methods.content = slot("content");
methods.trigger = slot("trigger");

// A number input's three. Every element carries them, as it carries `content`
// and `trigger`, because one prototype is shared by all of them.
methods.input = slot("input");
methods.decrement_button = slot("decrement_button");
methods.increment_button = slot("increment_button");

// An avatar's two. Base renders the image, or the fallback when there is no
// image, and never both.
methods.image = slot("image");
methods.fallback = slot("fallback");

// An accordion item's two. Both are read back for their own type rather than
// rendered, so both must be the part they name.
methods.header = slot("header");
methods.footer = slot("footer");
methods.panel = slot("panel");

// Focus is held by handle, so the element records the handle rather than the
// wrapper object around it — the same unwrapping `Input.new(state)` does.
methods.track_focus = function (handle) {
  if (typeof handle?.__handle !== "number") {
    throw new TypeError("track_focus(handle) expects a FocusHandle from cx.focus_handle(), not a name or an element");
  }
  __apply(this.__id, "track_focus", [handle.__handle]);
  return this;
};
// A virtualized list's scroll position, unwrapped exactly as `track_focus`
// unwraps a focus handle, and checked here for the same reason: a name or an
// element would be dropped on the Rust side and the list would simply never
// respond to `scroll_to_item`.
methods.track_scroll = function (handle) {
  if (typeof handle?.__handle !== "number") {
    throw new TypeError("track_scroll(handle) expects a ScrollHandle or VirtualListScrollHandle");
  }
  __apply(this.__id, "track_scroll", [handle.__handle]);
  return this;
};
// The second handle a combobox root needs: the one the keyboard moves to when
// the surface opens. Checked here for the same reason `track_focus` is — a
// name or an element would otherwise be dropped on the Rust side and the
// focus would simply never move.
methods.content_focus_handle = function (handle) {
  if (typeof handle?.__handle !== "number") {
    throw new TypeError(
      "content_focus_handle(handle) expects a FocusHandle from cx.focus_handle(), not a name or an element",
    );
  }
  __apply(this.__id, "content_focus_handle", [handle.__handle]);
  return this;
};
// State styles reuse the ordinary style methods on a detached element, so
// there is no second grammar for "what a style is".
const state = (name) =>
  function (declare) {
    const target = element(__state(this.__id, name));
    declare(target);
    return this;
  };

methods.hover = state("hover");
methods.active = state("active");
methods.focus = state("focus");
// Not a state: the filled part of a slider, declared the same way because
// it is the same thing — a detached element collecting styles. The shell
// positions the box; this says what it looks like.
methods.range_style = state("range_style");
// An OtpInput's cells. Not states either: the shell decides which template
// a cell gets, from the state, on every frame — but they are declared the
// same way, because what they collect is the same thing.
methods.cell_style = state("cell_style");
methods.cell_active_style = state("cell_active_style");
methods.caret_style = state("caret_style");
// Mirrors GPUI's `FluentBuilder::map`: unlike an ordinary element method,
// the callback decides the return type. Keeping this in JavaScript also
// avoids a host crossing for a purely fluent control-flow helper.
methods.map = function (transform) {
  return transform(this);
};

methods.when = function (condition, branch) {
  if (!condition) return this;
  const produced = branch(this);
  if (produced === undefined || produced === null) {
    throw new Error("when(...) must return the element");
  }
  return produced;
};
