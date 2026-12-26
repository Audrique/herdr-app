(() => {
  const hint = "the shell sandbox withholds dynamic code";
  const deny = (label) =>
    function () {
      throw new TypeError(`${label} is disabled: ${hint}`);
    };

  const replaceConstructor = (holder, value) => {
    // `GeneratorFunction.prototype.constructor` is non-writable but
    // configurable, so plain assignment is not enough.
    Object.defineProperty(Object.getPrototypeOf(holder), "constructor", {
      value,
      writable: true,
      enumerable: false,
      configurable: true,
    });
  };

  // Keep instanceof, call, apply and bind. Each function flavor has its own compiler.
  const blocked = deny("the Function constructor");
  blocked.prototype = Function.prototype;

  replaceConstructor(function () {}, blocked);
  replaceConstructor(async function () {}, deny("the AsyncFunction constructor"));
  replaceConstructor(function* () {}, deny("the GeneratorFunction constructor"));
  replaceConstructor(async function* () {}, deny("the AsyncGeneratorFunction constructor"));

  globalThis.Function = blocked;
  delete globalThis.eval;

  // Freeze the shared prototypes after replacing their constructors.
  for (const proto of [Object.prototype, Array.prototype, Function.prototype, String.prototype, Number.prototype]) {
    Object.freeze(proto);
  }
})();
