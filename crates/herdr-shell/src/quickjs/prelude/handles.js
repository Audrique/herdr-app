// Retained state is held by handle; the methods close over it so nothing has
// to read it back off `this`.
const retained = (handle) => ({ __handle: handle, release: () => __entity_release(handle) });

const tokenStateMethods = (handle, invoke) =>
  Object.fromEntries(
    [
      "content",
      "tokens",
      "replace_with_token",
      "replace_range_with_token",
      "set_selected_range",
      "selected_range",
      "replace",
    ].map((name) => [name, (...args) => invoke(handle, name, args)]),
  );
// A value is plain text or a content snapshot with tokens.
const setValue = (handle, setText, invoke) => (next) =>
  next !== null && typeof next === "object" ? invoke(handle, "set_value", [next]) : setText(handle, String(next ?? ""));
const inputState = (handle) => ({
  ...tokenStateMethods(handle, __input_token_call),
  ...retained(handle),
  value: () => __input_value(handle),
  set_value: setValue(handle, __input_set_value, __input_token_call),
  on: (event, handler) => __input_on(handle, String(event), handler),
  // What makes a text state a number state. There is no `NumberInputState`:
  // the step, the bounds and the mask are fields on this one, so a plain
  // input becomes a numeric one by being told about them.
  set_step: (step) => __input_set_step(handle, step === null || step === undefined ? null : Number(step)),
  set_min: (min) => __input_set_min(handle, min === null || min === undefined ? null : Number(min)),
  set_max: (max) => __input_set_max(handle, max === null || max === undefined ? null : Number(max)),
  set_masked: (masked) => __input_set_masked(handle, Boolean(masked)),
  set_loading: (loading) => __input_set_loading(handle, Boolean(loading)),
  focus: () => __input_focus(handle),
  blur: () => __input_blur(handle),
});

// The multi-line state shares almost all of its surface with the single-line
// one, and adds the three calls that only mean anything once text can wrap.
const textareaState = (handle) => ({
  ...tokenStateMethods(handle, __textarea_token_call),
  ...retained(handle),
  value: () => __textarea_value(handle),
  set_value: setValue(handle, __textarea_set_value, __textarea_token_call),
  on: (event, handler) => __textarea_on(handle, String(event), handler),
  set_rows: (rows) => __textarea_set_rows(handle, oneBased(rows, "set_rows(rows)")),
  set_auto_grow: (min_rows, max_rows) =>
    __textarea_set_auto_grow(
      handle,
      oneBased(min_rows, "set_auto_grow(min_rows, max_rows) min_rows"),
      oneBased(max_rows, "set_auto_grow(min_rows, max_rows) max_rows"),
    ),
  set_soft_wrap: (wrap) => __textarea_set_soft_wrap(handle, Boolean(wrap)),
  focus: () => __textarea_focus(handle),
  blur: () => __textarea_blur(handle),
});

// A slider's value crosses as an array either way, because a bare number
// cannot say whether the script meant one thumb or two.
const sliderValue = (values) => (values.length === 1 ? values[0] : values);
const sliderValues = (value, api) => {
  const finite = (each) => typeof each === "number" && Number.isFinite(each);
  if (Array.isArray(value)) {
    if (value.length !== 2 || !value.every(finite)) {
      throw new TypeError(api + " expects a finite number, or a pair [start, end] of them");
    }
    return [value[0], value[1]];
  }
  if (!finite(value)) {
    throw new TypeError(api + " expects a finite number, or a pair [start, end] of them");
  }
  return [value];
};

const sliderState = (handle) => ({
  ...retained(handle),
  value: () => sliderValue(__slider_value(handle)),
  set_value: (next) => __slider_set_value(handle, sliderValues(next, "set_value(value)")),
  min_value: () => __slider_bounds(handle)[0],
  max_value: () => __slider_bounds(handle)[1],
  step_value: () => __slider_bounds(handle)[2],
  on: (event, handler) => __slider_on(handle, String(event), handler),
});

// A one-time code. `len` is read rather than set: base fixes it when the
// state is created and offers no setter, because it is what the state is.
const otpState = (handle) => ({
  ...retained(handle),
  value: () => __otp_value(handle),
  set_value: (next) => __otp_set_value(handle, String(next ?? "")),
  len: () => __otp_len(handle),
  is_masked: () => __otp_is_masked(handle),
  set_masked: (masked) => __otp_set_masked(handle, Boolean(masked)),
  focus: () => __otp_focus(handle),
  on: (event, handler) => __otp_on(handle, String(event), handler),
});

// A calendar's month, and the date chosen in it.
//
// `month_days()` is the reason this is bound at all: which dates fall in
// which week, where the neighbouring months' days go, and how many weeks
// this month needs. Everything else here is what it takes to move that grid
// and read what was picked from it.
//
// The wire is a flat two-slot array either way; the narrowing to `null`, a
// string or a pair happens here so a script never sees the flat form.
// Reads the variant off the slot count, exactly as `calendarParts` writes
// it. Looking at whether the second slot is null instead would collapse a
// range whose end is not chosen yet into a bare string — losing the one
// thing that distinguishes it from a single date, and losing it only in the
// half-finished state a range picker spends most of its time in.
const calendarDate = (parts) => {
  if (parts.length === 2) return [parts[0] ?? null, parts[1] ?? null];
  return parts[0] ?? null;
};
// How many slots go over is what says which `Date` was meant, and it has to:
// a single day and a range whose end is not chosen yet are different states
// to base — `is_single`, `is_complete` and `is_in_range` all branch on it —
// but they read back as the same string, so the wire cannot recover the
// difference from the values alone.
const calendarParts = (value, api) => {
  if (value === null || value === undefined) return [null];
  if (Array.isArray(value)) {
    if (value.length !== 2) {
      throw new TypeError(`${api} range expects a two-element array [start, end]`);
    }
    return [value[0] ?? null, value[1] ?? null];
  }
  if (typeof value !== "string") {
    throw new TypeError(`${api} expects null, a "YYYY-MM-DD" string, or a pair of those`);
  }
  return [value];
};
const calendarState = (handle) => ({
  ...retained(handle),
  month_days: () => __calendar_month_days(handle),
  year: () => __calendar_year(handle),
  month: () => __calendar_month(handle),
  today: () => __calendar_today(handle),
  value: () => calendarDate(__calendar_value(handle)),
  set_value: (next) => __calendar_set_value(handle, calendarParts(next, "set_value(value)")),
  next_month: () => __calendar_next_month(handle),
  prev_month: () => __calendar_prev_month(handle),
  on: (event, handler) => __calendar_on(handle, String(event), (parts, cx) => handler(calendarDate(parts), cx)),
});

const focusHandle = (handle) => ({
  ...retained(handle),
  focus: () => __focus_focus(handle),
  is_focused: () => __focus_is_focused(handle),
});

// `__entity` is the discriminant `.child()` needs: every retained handle in
// this API is a `{__handle: number}` wrapper, so a focus handle and an entity
// are otherwise indistinguishable, and mounting the wrong one would report a
// released view rather than the mistake that was made.
const entity = (handle) => ({
  __entity: true,
  __handle: handle,
  set_props: (props) => __view_set_props(handle, props),
  release: () => __view_release(handle),
});
const scrollPosition = (handle) => ({
  offset: () => {
    const [x, y] = __scroll_offset(handle);
    return { x, y };
  },
  content_size: () => {
    const [width, height] = __scroll_content_size(handle);
    return { width, height };
  },
  viewport_size: () => {
    const [width, height] = __scroll_viewport_size(handle);
    return { width, height };
  },
});

const scrollHandle = (handle) => ({
  ...retained(handle),
  list_position: (item) => {
    if (item !== undefined && (!Number.isSafeInteger(item) || item < 0)) {
      throw new TypeError("list_position needs a whole, non-negative index");
    }
    const [index, offset, height] = __list_position(handle, item);
    return index === undefined ? null : { index, offset, height };
  },
  scroll_to_item: (index, offset) => {
    if (!Number.isSafeInteger(index) || index < 0) {
      throw new TypeError("scroll_to_item(index) needs a whole, non-negative index");
    }
    if (offset !== undefined && !Number.isFinite(offset)) {
      throw new TypeError("scroll_to_item needs a finite offset");
    }
    __scroll_to_item(handle, index, offset);
  },
  ...scrollPosition(handle),
});

const virtualScrollHandle = (handle) => ({
  ...retained(handle),
  // The strategy is base's own word for where the item lands. `top` puts it
  // at the near edge, `center` in the middle; base's default is `top`.
  scroll_to_item: (index, strategy) => {
    if (!Number.isInteger(index) || index < 0) {
      throw new TypeError("scroll_to_item(index) needs a whole, non-negative index");
    }
    __virtual_scroll_to_item(handle, index, String(strategy ?? "top"));
  },
  scroll_to_bottom: () => __virtual_scroll_to_bottom(handle),
  ...scrollPosition(handle),
});
