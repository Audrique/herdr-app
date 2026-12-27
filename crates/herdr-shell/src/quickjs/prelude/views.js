let deferInit = false;
globalThis.__construct = (Class) => {
  deferInit = true;
  try {
    return new Class();
  } finally {
    deferInit = false;
  }
};
// `init` gets the async flavor, and both of its paths get the same one. That
// is the honest shape: `init` exists to set up things that outlive the call —
// tasks, timers, retained handles — so the context it hands to them must
// outlive it too. A call-scoped `cx` here could not be given to the very work
// `init` is for.
globalThis.__initialize = (instance, props) => {
  if (typeof instance.init === "function") instance.init(props, __async_cx());
};
// This journals ordinary reachable object and callable descriptors only. Restoration succeeds
// only while post-update descriptors remain legally redefinable/deletable.
// Reflection cannot see private/internal slots or undo non-configurable
// additions/hardening; the public declaration documents that boundary.
globalThis.__checkpoint_view = (instance) => {
  const snapshots = [];
  const seen = new Set();
  const pending = [instance];
  let propertyCount = 0;
  while (pending.length > 0) {
    const value = pending.pop();
    if (value === null || (typeof value !== "object" && typeof value !== "function") || seen.has(value)) continue;
    if (snapshots.length >= 10_000) {
      throw new RangeError("a nested view update reached the 10,000-object rollback limit");
    }
    seen.add(value);
    const descriptors = Object.getOwnPropertyDescriptors(value);
    const keys = Reflect.ownKeys(descriptors);
    propertyCount += keys.length;
    if (propertyCount > 100_000) {
      throw new RangeError("a nested view update reached the 100,000-property rollback limit");
    }
    snapshots.push([value, descriptors]);
    for (const key of keys) {
      const descriptor = descriptors[key];
      if (Object.prototype.hasOwnProperty.call(descriptor, "value")) {
        pending.push(descriptor.value);
      }
    }
  }
  return () => {
    for (let index = snapshots.length - 1; index >= 0; index -= 1) {
      const [value, descriptors] = snapshots[index];
      const saved = new Set(Reflect.ownKeys(descriptors));
      for (const key of Reflect.ownKeys(value)) {
        if (!saved.has(key)) {
          const current = Object.getOwnPropertyDescriptor(value, key);
          if (current?.configurable) delete value[key];
        }
      }
      Object.defineProperties(value, descriptors);
    }
  };
};

class View {
  constructor(props) {
    // `new MyView(props)` from script reaches `init` without the host's
    // generation, so the context here is the async flavor — it resolves
    // whichever call is running, and says so if there is none.
    if (!deferInit && typeof this.init === "function") this.init(props, __async_cx());
  }
}

// A dialog and a sheet are views whose `render` is the author's function.
// That is the whole of the wrapping: a script view is an object with a
// `render`, so a content function already is one, once it is given the name.
const contentView = (build, api) => {
  if (typeof build !== "function") {
    throw new TypeError(api + " takes a function returning an element, not an element and not a view class");
  }
  return { render: () => build() };
};
