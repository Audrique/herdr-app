const finiteNonNegative = (value, name) => {
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0) {
    throw new TypeError(name + " must be a finite non-negative number");
  }
  return value;
};

const finitePositive = (value, name) => {
  if (typeof value !== "number" || !Number.isFinite(value) || value <= 0) {
    throw new TypeError(name + " must be a finite positive number");
  }
  return value;
};

const oneBased = (value, name) => {
  if (!Number.isInteger(value) || value < 1) {
    throw new TypeError(name + " must be a whole number of at least 1");
  }
  return value;
};
const finiteDuration = (value, name) => {
  value = finiteNonNegative(value, name);
  if (value > 86400000) throw new RangeError(name + " must not exceed 86400000 milliseconds");
  return value;
};

for (const [name, values] of Object.entries(checkedMethods)) {
  methods[name] = function (value) {
    value = String(value);
    if (!values.includes(value)) {
      const expected =
        name === "anchor"
          ? "one of " + values.join(", ")
          : values.slice(0, -1).join(", ") + " or " + values[values.length - 1];
      throw new TypeError(`${name}(value) must be ${expected}; got ${JSON.stringify(value)}`);
    }
    __apply(this.__id, name, [value]);
    return this;
  };
}
