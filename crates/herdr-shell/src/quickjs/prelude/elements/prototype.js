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

for (let i = 0; i < nullary.length; i += 1) {
  defineNullaryStyle(nullary[i], indexes[i]);
}
for (let i = 0; i < parametric.length; i += 1) {
  defineParamStyle(parametric[i], i);
}
for (const name of bindings.simple) define(name);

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
for (const name of bindings.slots) {
  methods[name] = function (element) {
    __apply(this.__id, name, [element.__id]);
    return this;
  };
}

const track = (name, expected) =>
  function (handle) {
    if (typeof handle?.__handle !== "number") {
      throw new TypeError(name + "(handle) expects a " + expected);
    }
    __apply(this.__id, name, [handle.__handle]);
    return this;
  };

methods.track_focus = track("track_focus", "FocusHandle from cx.focus_handle(), not a name or an element");
methods.track_scroll = track("track_scroll", "ScrollHandle or VirtualListScrollHandle");
methods.content_focus_handle = track(
  "content_focus_handle",
  "FocusHandle from cx.focus_handle(), not a name or an element",
);

for (const name of bindings.states) {
  methods[name] = function (declare) {
    declare(element(__state(this.__id, name)));
    return this;
  };
}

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
