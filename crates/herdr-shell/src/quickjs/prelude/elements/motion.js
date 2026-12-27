methods.transition = function (property, options) {
  property = String(property);
  const policy = typeof options === "number" ? { duration: options } : (options ?? {});
  const duration = finiteDuration(policy.duration ?? 0, "transition duration");
  const delay = finiteDuration(policy.delay ?? 0, "transition delay");
  const easing = policy.easing ?? "ease-out";
  __apply(this.__id, "transition", [property, duration, delay, easing]);
  return this;
};

methods.spring = function (property, options) {
  property = String(property);
  const policy = options ?? {};
  const response = finiteDuration(policy.response ?? 250, "spring response");
  const damping = policy.damping ?? 1;
  const epsilon = policy.epsilon ?? 0.001;
  __apply(this.__id, "spring", [property, response, damping, epsilon]);
  return this;
};

// looping animation that never re-enters the script. `frames` shows
// one string after another as the element's text (a spinner); `loop` swings
// a property between two values. Both run on a clock shared by every view,
// so spinners stay in step, and only while the element is drawn.
methods.frames = function (list, ms) {
  if (!Array.isArray(list) || list.length === 0) {
    throw new TypeError("frames(list, ms) expects a non-empty array of strings");
  }
  const step = finiteDuration(ms ?? 100, "frames interval");
  if (step < 16) throw new RangeError("frames interval must be at least 16 milliseconds");
  __apply(this.__id, "frames", [step, ...list]);
  return this;
};

methods.loop = function (property, options) {
  property = String(property);
  const policy = options ?? {};
  const { from, to } = policy;
  const period = finiteDuration(policy.period ?? 1000, "loop period");
  if (period < 100) throw new RangeError("loop period must be at least 100 milliseconds");
  const easing = policy.easing ?? "ease-in-out";
  __apply(this.__id, "loop", [property, from, to, period, easing]);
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
