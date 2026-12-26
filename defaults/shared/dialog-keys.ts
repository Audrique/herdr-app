import type { Context, Element, KeyEvent, FocusHandle, ClickEvent } from "gpui-kit";
import type { InputState, TextareaState } from "gpui-base";
import { div } from "gpui-kit";
import { v_flex } from "gpui-base";
import { shared, theme } from "herdr";
import { renderBar } from "./bar.js";
import { dialogMode } from "./field-outline.js";
import { keyLabel, keyName } from "./keynames.js";

// Pointer and keyboard activation share the same action. Keyboard selection has no click event.
export type ControlAction = (event: ClickEvent | undefined, cx: Context) => void;

type Inputs = Record<string, InputState | TextareaState>;
type OnKey = (key: string | undefined, cx: Context, event?: KeyEvent) => void;
interface PopupList {
  count: number;
  index(): number;
  select(at: number, cx: Context): void;
  page?: number;
  wrapArrows?: boolean;
}
type Popup<Field extends string | null> = (
  | { rows?: Array<Array<string>>; list?: never; activate?: (field: Field, cx: Context) => void }
  | { list: PopupList; rows?: never; activate?: (at: number, cx: Context) => void }
) & {
  cancel?: (cx: Context) => void;
  // Read-only content above an action row can scroll without changing which
  // button Enter activates. Keep gg, G, Tab and horizontal motion on buttons.
  scroll?: (key: "up" | "down" | "pageup" | "pagedown", cx: Context) => void;
  editable?: (field: Field) => boolean;
  shortcut?: (event: KeyEvent, cx: Context) => boolean;
};

export function managed() {
  const state = shared("whistle");
  return shared("layout") === "main" && state?.sticky && state.enabled && !state.inert;
}

type Hint = [action: string, label: string];
const fallback: Record<string, string> = {
  left: "h",
  down: "j",
  up: "k",
  right: "l",
  cancel: "Esc",
  next: "Tab",
  previous: "Shift+Tab",
  edit: "i",
  pick: "Enter",
  filter: "/",
  "close-tab": "Ctrl+D",
};

function aliases() {
  return managed() ? shared("whistle")?.desktop?.dialog : undefined;
}

export function dialogLabel(action: string, keys = aliases()) {
  if (!keys) {
    return fallback[action] ?? (action.startsWith("agent-") ? action.slice(6) : "");
  }
  const key = keys[action]?.[0];
  return key ? keyLabel(key) : "";
}

export function dialogHints(...items: Array<Hint>) {
  const bindings = aliases();
  const groups: Record<string, Array<string>> = {
    move: ["left", "down", "up", "right"],
    horizontal: ["left", "right"],
    vertical: ["down", "up"],
  };
  return items
    .map(([name, label]) => {
      const keys = (groups[name] ?? [name])
        .map((action) => dialogLabel(action, bindings))
        .filter(Boolean)
        .join(name === "move" ? " " : "/");
      return keys && keys + "  " + label;
    })
    .filter(Boolean)
    .join(" · ");
}

export function dialogShortcut(e: KeyEvent, action: string, original: string) {
  if (e.modifiers?.function) {
    return false;
  }
  const keys = aliases();
  return (keys ? (keys[action] ?? []) : [original]).includes(keyName(e));
}

interface DialogOptions {
  fill?: boolean;
  height?: number;
  editable?: boolean;
  label?: string | Array<Hint>;
}

// Keep the mode outside the body so padding and scrolling never move the bar.
// Fixed dialogs share their height with it. Menus grow to fit their rows.
export function withDialogBar(body: Element, { fill, height, editable, label }: DialogOptions = {}, typing = false) {
  if (!managed()) {
    return height ? body.h(height) : body;
  }
  const mode = dialogMode(typing);
  const hint = Array.isArray(label)
    ? dialogHints(...label)
    : (label ??
      (typing
        ? dialogHints(["cancel", "Close"])
        : editable
          ? dialogHints(["edit", "Edit"], ["move", "Move"], ["pick", "Select"])
          : dialogHints(["move", "Move"], ["pick", "Select"])));
  const root = v_flex().w_full().min_h(0);
  if (height) {
    root.h(height);
  } else if (fill) {
    root.h_full();
  }
  return root.child(fill || height ? body.flex_1().min_h(0) : body).child(
    div()
      .h(mode.height)
      .flex_none()
      .child(renderBar({ ...mode, label: hint }, theme(), () => {})),
  );
}

export function dialogBorder(el: Element, typing: boolean, selected = true) {
  if (!selected || !managed()) {
    return el;
  }
  const { width, color } = dialogMode(typing);
  return el.border(width).border_color(color ?? theme().accent);
}

// Paint inside the row without changing its size or overriding the absolute
// positioning used by the picker for scrolled results.
export function dialogOutline(el: Element, typing = false) {
  if (!managed()) {
    return el;
  }
  return el.child(dialogBorder(div().absolute().inset_0().rounded(6), typing));
}

const directions: Record<string, string> = { h: "left", j: "down", k: "up", l: "right" };

const commands: Record<string, string> = {
  edit: "i",
  first: "g",
  pick: "enter",
  cancel: "escape",
  filter: "/",
  "page-up": "pageup",
  "page-down": "pagedown",
};

export function dialogKey(
  event: Omit<KeyEvent, "modifiers"> & { modifiers?: Partial<KeyEvent["modifiers"]> },
  typing = false,
) {
  const { key, key_char, modifiers: m = {}, is_held } = event;
  const keys = aliases();
  if (keys) {
    if (
      m.function ||
      !key ||
      (typing && (key.length === 1 || key === "space") && !m.control && !m.alt && !m.platform)
    ) {
      return;
    }
    const stroke = keyName({
      ...event,
      key_char: key_char || (m.shift && key.length === 1 ? key.toUpperCase() : undefined),
    });
    const action = Object.keys(keys).find((name) => keys[name].includes(stroke));
    if (!action || (is_held && ["pick", "edit", "filter"].includes(action))) {
      return;
    }
    if (typing && ["edit", "filter", "first", "last", "row-start", "row-end", "left", "right"].includes(action)) {
      return;
    }
    return commands[action] ?? action;
  }
  if (m.control || m.alt || m.platform || m.function) {
    return;
  }
  if (key === "tab") {
    return m.shift ? "previous" : "next";
  }
  if (is_held && (key === "enter" || key === "i")) {
    return;
  }
  if (key.length !== 1) {
    return m.shift ? undefined : key;
  }
  if (typing || !managed()) {
    return;
  }
  // GPUI reports shifted punctuation in key_char, not necessarily in key.
  const char = key_char || (m.shift ? key.toUpperCase() : key);
  if (char === "G") {
    return "last";
  }
  if (char === "0" || char === "^") {
    return "row-start";
  }
  if (char === "$") {
    return "row-end";
  }
  if (!m.shift) {
    return directions[key] ?? key;
  }
}

export function listMotion(key: string | undefined) {
  return key !== undefined && ["up", "down", "first", "last", "row-start", "row-end"].includes(key);
}

export function listIndex(at: number, key: string | undefined, count: number) {
  if (key === "first" || key === "row-start") {
    return 0;
  }
  if (key === "last" || key === "row-end") {
    return Math.max(0, count - 1);
  }
  const delta = key === "up" ? -1 : key === "down" ? 1 : 0;
  return Math.max(0, Math.min(count - 1, at + delta));
}

// A two-button footer is one row. Vertical entry lands on its primary (right)
// button. Only explicit Tab traversal cycles through the entire form.
export function neighbor(rows: Array<Array<string>>, field: string, key: string) {
  const y = rows.findIndex((row) => row.includes(field));
  if (y < 0) {
    return field;
  }
  const row = rows[y];
  if (key === "first") {
    return rows[0][0] ?? field;
  }
  if (key === "last") {
    return rows.at(-1)?.at(-1) ?? field;
  }
  if (key === "row-start") {
    return row[0];
  }
  if (key === "row-end") {
    return row.at(-1) ?? field;
  }
  if (key === "next" || key === "previous") {
    const fields = rows.flat();
    const step = key === "next" ? 1 : -1;
    return fields[(fields.indexOf(field) + step + fields.length) % fields.length];
  }
  if (key === "left" || key === "right") {
    return row[row.indexOf(field) + (key === "left" ? -1 : 1)] ?? field;
  }
  if (key === "up" || key === "down") {
    return rows[y + (key === "down" ? 1 : -1)]?.at(-1) ?? field;
  }
  return field;
}

// Utilities need the same selection guarantees as popups, without taking
// native focus. Keep one cursor per independently changing list.
export class ListSelection<T> {
  declare listIds?: Array<string> | null;
  declare identify: (item: T) => string;

  // Remember the *rendered* IDs, not just an index. A list can reorder
  // between paints (agent status, asynchronous menu items). Losing the row
  // leaves no selection until the user moves or explicitly resets the list.
  reconcile(items: Array<T>, at: number, identify: (item: T) => string) {
    const previous = this.listIds?.[at];
    this.identify = identify;
    this.listIds = items.map((item) => identify(item));
    if (previous !== undefined) {
      return this.listIds.indexOf(previous);
    }
    return Math.min(at, Math.max(0, items.length - 1));
  }

  resetList() {
    this.listIds = null;
  }

  chosen(items: Array<T>, at: number) {
    if (!this.listIds) {
      return items[at];
    }
    const id = this.listIds[at];
    return id === undefined ? undefined : items.find((item) => this.identify(item) === id);
  }
}

// Keep the anchor's mode, selection and Resize target untouched. The focused
// dialog handles the actual layout action, not a second copy of keys.json.
export class DialogKeys<Initial extends string | null = string, Item = never> extends ListSelection<Item> {
  field: string | Initial;
  readonly handle: FocusHandle;
  readonly inputs: Inputs = {};
  typing: boolean;
  pendingG: string | null = null;
  readonly controls = new Map<string, ControlAction>();

  constructor(cx: Context, field: Initial, inputs: Inputs = {}, onFocus?: (field: string) => void) {
    super();
    this.handle = cx.focus_handle();
    this.field = field;
    this.typing = field !== null && Boolean(inputs[field]);
    this.handle.focus();
    this.registerInputs(inputs, onFocus);
  }

  get currentInput() {
    return this.field === null ? undefined : this.inputs[this.field];
  }

  registerInputs(inputs: Inputs, onFocus?: (field: string) => void) {
    Object.assign(this.inputs, inputs);
    for (const [name, input] of Object.entries(inputs)) {
      input.on("focus", (_e, cx) => {
        this.field = name;
        this.typing = true;
        this.pendingG = null;
        onFocus?.(name);
        cx.notify();
      });
    }
  }

  // Rebuild this list from the enabled controls on every paint. A control
  // which disappears must never silently pass Enter to its replacement.
  control(id: string, action: ControlAction) {
    return (el: Element) => {
      this.controls.set(id, action);
      return el.on_click(action).when(this.field === id && !this.typing, dialogOutline);
    };
  }

  controlKey(key: string, cx: Context, parent: string) {
    if (this.typing || this.field === null) {
      return false;
    }
    const ids = [...this.controls.keys()];
    const at = ids.indexOf(this.field);
    if (key === "enter" && this.field !== parent) {
      this.controls.get(this.field)?.(undefined, cx);
    } else if (this.field === parent) {
      if (!["right", "next", "previous", "enter"].includes(key)) {
        return false;
      }
      this.move((key === "previous" ? ids.at(-1) : ids[0]) ?? "content", cx);
    } else if (key === "left" || (key === "previous" && at <= 0) || (key === "next" && at === ids.length - 1)) {
      this.move(parent, cx);
    } else if (listMotion(key) || key === "next" || key === "previous" || key === "right") {
      const motion = key === "next" || key === "right" ? "down" : key === "previous" ? "up" : key;
      this.move(ids[listIndex(at, motion, ids.length)] ?? "content", cx);
    } else {
      return false;
    }
    cx.stop_propagation();
    return true;
  }

  // Inputs can be mounted after their root. Never let a delayed retry take
  // the keyboard back from a user who has already entered Normal.
  autofocus(cx: Context, delay = 600) {
    const field = this.field;
    cx.timer.after(delay, () => {
      if (this.typing && this.field === field && this.handle.is_focused()) {
        this.currentInput?.focus();
      }
    });
  }

  move(field: string | Initial, cx: Context) {
    this.pendingG = null;
    this.field = field;
    this.typing = false;
    this.handle.focus();
    cx.notify();
  }

  bind(root: Element, onKey: OnKey, editable = () => true) {
    const normal = (_e: unknown, cx: Context) => this.move(this.field, cx);
    const traverse = (key: string) => (_e: unknown, cx: Context) => {
      this.move(this.field, cx);
      onKey(key, cx);
    };
    return root
      .track_focus(this.handle)
      .when(!!managed(), (el) =>
        el
          .key_context("WhistleDialog")
          .on_action("nix-whistle.mode:whistle", normal)
          .on_action("nix-whistle.switch-mode", normal)
          .on_action("dialog.next", traverse("next"))
          .on_action("dialog.previous", traverse("previous")),
      )
      .on_key_down((e, cx) => {
        let key = dialogKey(e, this.typing);
        if (key === "g") {
          cx.stop_propagation();
          if (e.is_held) {
            return;
          }
          const stroke = e.keystroke ?? e.key;
          if (this.pendingG !== stroke) {
            this.pendingG = stroke;
            return;
          }
          key = "first";
        }
        this.pendingG = null;
        const input = this.currentInput;
        if (key === "i" && input && editable()) {
          input.focus();
          cx.stop_propagation();
        } else {
          onKey(key, cx, e);
        }
      });
  }

  // Describe the controls rendered now. Forms move focus between field IDs;
  // a result list moves an independent cursor, even while typing in its filter.
  // Read that cursor at key time: repeats can arrive before another render.
  // Supply rows OR { count, index(), select(at, cx) } as list. activate gets
  // the field ID or list index. Only registered inputs can pass editable.
  popup(root: Element, { rows, list, activate, cancel, editable, shortcut, scroll }: Popup<string | Initial>) {
    const visible = () => {
      const field = this.field;
      return !rows || (field !== null && rows.some((row) => row.includes(field)));
    };
    const canEdit = () => visible() && (!editable || editable(this.field));
    const onKey = (key: string | undefined, cx: Context, event?: KeyEvent) => {
      if (key === "escape" && cancel) {
        cancel(cx);
      } else if (key === "enter" && !this.typing) {
        if (list) {
          const at = list.index();
          if (at >= 0 && at < list.count) {
            activate?.(at, cx);
          }
        } else if (visible()) {
          activate?.(this.field, cx);
        }
      } else if (list && (listMotion(key) || (list.page && (key === "pageup" || key === "pagedown")))) {
        const at = list.index();
        // Wrapping is an explicit exception for physical arrows, never j/k.
        const wrap = at >= 0 && list.wrapArrows && list.count && event?.key === key && (key === "up" || key === "down");
        const next =
          list.page && (key === "pageup" || key === "pagedown")
            ? Math.max(0, Math.min(list.count - 1, at + (key === "pageup" ? -list.page : list.page)))
            : wrap
              ? (at + (key === "down" ? 1 : -1) + list.count) % list.count
              : listIndex(at, key, list.count);
        if (list.count && next !== at) {
          list.select(next, cx);
          cx.notify();
        }
      } else if (
        rows &&
        !this.typing &&
        scroll &&
        (key === "up" || key === "down" || key === "pageup" || key === "pagedown")
      ) {
        scroll(key, cx);
      } else if (rows && !this.typing && key && this.field !== null) {
        const next = neighbor(rows, this.field, key);
        if (next !== this.field) {
          this.move(next, cx);
        }
      } else if (!event || !shortcut?.(event, cx)) {
        return;
      }
      cx.stop_propagation();
    };
    // Let the host handle overlay.close synchronously. Deferring it through
    // JS can swallow a motion dispatched immediately after Escape. The plain
    // Escape fallback above still works in a non-modal window.
    return this.bind(root, onKey, canEdit);
  }

  frame(body: Element, options: DialogOptions = {}) {
    const editable = options.editable !== false && Boolean(this.currentInput);
    return withDialogBar(body, { ...options, editable }, this.typing && editable);
  }
}
