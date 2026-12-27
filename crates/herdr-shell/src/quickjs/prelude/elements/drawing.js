const coordinate = (value, name) => {
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (typeof value === "string" && /^-?(?:\d+(?:\.\d*)?|\.\d+)%$/.test(value)) return value;
  throw new TypeError(name + " must be a finite pixel number or percentage string");
};

const background = (kind, values, opacityFactor = 1, colorSpace = "srgb") =>
  Object.freeze({
    __background: true,
    kind,
    values: Object.freeze(values),
    opacityFactor,
    colorSpace,
    opacity(factor) {
      return background(kind, values, finiteNonNegative(factor, "background opacity"), colorSpace);
    },
    color_space(space) {
      space = String(space).toLowerCase();
      if (!["srgb", "oklab"].includes(space)) throw new TypeError("background color_space must be srgb or oklab");
      return background(kind, values, opacityFactor, space);
    },
  });

const asBackground = (value) => (value?.__background ? value : background("solid", [String(value)]));

const pathBuilder = (fill, width) => {
  const commands = [];
  const builder = {};
  const command =
    (name, arity, coordinateCount = arity) =>
    (...args) => {
      if (args.length < arity) throw new TypeError(name + " expects at least " + arity + " argument(s)");
      for (let index = 0; index < coordinateCount; index++) coordinate(args[index], name + " coordinate");
      commands.push(Object.freeze([name, ...args]));
      return builder;
    };
  builder.move_to = command("move_to", 2);
  builder.line_to = command("line_to", 2);
  builder.curve_to = command("curve_to", 4);
  builder.cubic_bezier_to = command("cubic_bezier_to", 6);
  builder.arc_to = (...args) => {
    if (args.length < 7) throw new TypeError("arc_to expects at least 7 argument(s)");
    coordinate(args[0], "arc x radius");
    coordinate(args[1], "arc y radius");
    if (typeof args[2] !== "number" || !Number.isFinite(args[2])) throw new TypeError("arc rotation must be finite");
    coordinate(args[5], "arc destination x");
    coordinate(args[6], "arc destination y");
    commands.push(Object.freeze(["arc_to", ...args]));
    return builder;
  };
  builder.close = () => {
    commands.push(Object.freeze(["close"]));
    return builder;
  };
  builder.dash_array = (values) => {
    if (fill) throw new TypeError("dash_array is only available on stroke paths");
    if (
      !Array.isArray(values) ||
      values.some((value) => typeof value !== "number" || !Number.isFinite(value) || Math.fround(value) <= 0)
    ) {
      throw new TypeError("dash_array(values) expects positive finite pixel numbers");
    }
    commands.push(Object.freeze(["dash_array", ...values]));
    return builder;
  };
  builder.add_polygon = (points, closed = true) => {
    if (!Array.isArray(points) || points.length === 0)
      throw new TypeError("add_polygon(points) expects a non-empty array");
    points.forEach((point, index) => {
      if (!Array.isArray(point) || point.length < 2) throw new TypeError("each polygon point must be [x, y]");
      command(index === 0 ? "move_to" : "line_to", 2)(point[0], point[1]);
    });
    if (closed) builder.close();
    return builder;
  };
  builder.build = () =>
    Object.freeze({
      __path: true,
      fill,
      width,
      commands: Object.freeze(commands.slice()),
    });
  return builder;
};

const paintPath = (pathValue, paintValue) => {
  if (!pathValue?.__path)
    throw new TypeError("window.paint_path(path, background) expects a Path built by PathBuilder");
  const paint = asBackground(paintValue);
  const object = element(
    __path(
      pathValue.fill,
      paint.kind,
      paint.values.map(String),
      paint.opacityFactor,
      paint.colorSpace,
      pathValue.width,
    ),
  );
  for (const [name, ...args] of pathValue.commands) __apply(object.__id, name, args);
  return object;
};
