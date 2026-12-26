const animatedProperty = (value, method) => {
  const property = String(value);
  if (!["opacity", "width", "height", "left", "top"].includes(property)) {
    throw new TypeError(
      `${method}(property, policy) supports opacity, width, height, left or top; got ${JSON.stringify(property)}`,
    );
  }
  return property;
};

methods.transition = function (property, options) {
  property = animatedProperty(property, "transition");
  const policy = typeof options === "number" ? { duration: options } : (options ?? {});
  const duration = finiteDuration(policy.duration ?? 0, "transition duration");
  const delay = finiteDuration(policy.delay ?? 0, "transition delay");
  const easing = policy.easing ?? "ease-out";
  if (!["linear", "ease-in", "ease-out", "ease-in-out"].includes(easing)) {
    throw new TypeError(
      "transition easing must be linear, ease-in, ease-out or ease-in-out; got " + JSON.stringify(easing),
    );
  }
  __apply(this.__id, "transition", [property, duration, delay, easing]);
  return this;
};

methods.spring = function (property, options) {
  property = animatedProperty(property, "spring");
  const policy = options ?? {};
  const response = finiteDuration(policy.response ?? 250, "spring response");
  const damping = finiteNonNegative(policy.damping ?? 1, "spring damping");
  const epsilon = finitePositive(policy.epsilon ?? 0.001, "spring epsilon");
  __apply(this.__id, "spring", [property, response, damping, epsilon]);
  return this;
};

// looping animation that never re-enters the script. `frames` shows
// one string after another as the element's text (a spinner); `loop` swings
// a property between two values. Both run on a clock shared by every view,
// so spinners stay in step, and only while the element is drawn.
methods.frames = function (list, ms) {
  if (!Array.isArray(list) || list.length === 0 || !list.every((s) => typeof s === "string")) {
    throw new TypeError("frames(list, ms) expects a non-empty array of strings");
  }
  const step = finiteDuration(ms ?? 100, "frames interval");
  if (step < 16) throw new RangeError("frames interval must be at least 16 milliseconds");
  __apply(this.__id, "frames", [step, ...list]);
  return this;
};

methods.loop = function (property, options) {
  property = animatedProperty(property, "loop");
  const policy = options ?? {};
  if (typeof policy.from !== "number" || typeof policy.to !== "number") {
    throw new TypeError("loop(property, policy) needs numbers for from and to");
  }
  const period = finiteDuration(policy.period ?? 1000, "loop period");
  if (period < 100) throw new RangeError("loop period must be at least 100 milliseconds");
  const easing = policy.easing ?? "ease-in-out";
  if (!["linear", "ease-in", "ease-out", "ease-in-out"].includes(easing)) {
    throw new TypeError("loop easing must be linear, ease-in, ease-out or ease-in-out; got " + JSON.stringify(easing));
  }
  __apply(this.__id, "loop", [property, policy.from, policy.to, period, easing]);
  return this;
};

// an svg turning once every `ms`, forever (a spinner), natively.
methods.spin = function (ms) {
  const period = finiteDuration(ms ?? 1000, "spin period");
  if (period < 100) throw new RangeError("spin period must be at least 100 milliseconds");
  __apply(this.__id, "spin", [period]);
  return this;
};
methods.frame_budget = function (milliseconds) {
  __apply(this.__id, "frame_budget", [finitePositive(milliseconds, "frame_budget")]);
  return this;
};
