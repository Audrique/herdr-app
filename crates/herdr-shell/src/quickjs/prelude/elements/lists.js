const checkListArgs = (shape, item_count, get_key, render, renderHint) => {
  if (!Number.isInteger(item_count) || item_count < 0) {
    throw new TypeError(shape + " needs a whole, non-negative item_count");
  }
  if (typeof get_key !== "function") {
    throw new TypeError(shape + " needs get_key(index) to return each item's stable string key");
  }
  if (typeof render !== "function") {
    throw new TypeError(shape + " needs a render function; it is called " + renderHint);
  }
};

const RANGE_HINT = "once per visible range, not once per item";

const virtualList = (build, name) => (id, item_count, item_sizes, get_key, render) => {
  const shape = name + "(id, item_count, item_sizes, get_key, render)";
  checkListArgs(shape, item_count, get_key, render, RANGE_HINT);
  if (Array.isArray(item_sizes) && item_sizes.length !== item_count) {
    throw new TypeError(
      shape +
        " was given " +
        item_sizes.length +
        " item sizes for " +
        item_count +
        " items; pass one number for a uniform extent, or one per item",
    );
  }
  return element(build(String(id), item_count, item_sizes, get_key, render));
};

// `list` and `uniform_list`: GPUI's own lazy lists. Both cross the boundary
// the way a virtual list does -- one renderer per visible range -- so a
// `list` renderer written per item is folded into a range here, once, rather
// than teaching the host a second calling convention.
const lazyList = (build, name, perItem) => (id, item_count, get_key, render) => {
  const shape = name + "(id, item_count, get_key, render)";
  checkListArgs(
    shape,
    item_count,
    get_key,
    render,
    perItem ? "once per item on screen, with the item's index" : RANGE_HINT,
  );
  const describe = perItem
    ? (range, cx) => {
        const items = [];
        for (let index = range.start; index < range.end; index++) {
          items.push(render(index, cx));
        }
        return items;
      }
    : render;
  return element(build(String(id), item_count, get_key, describe));
};
