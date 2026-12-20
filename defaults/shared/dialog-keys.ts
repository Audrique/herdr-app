import type { Context, Element, KeyEvent, FocusHandle } from "gpui-kit";
import type { InputState, TextareaState } from "gpui-base";
import { div } from "gpui-kit";
import { shared, theme } from "herdr";
import { renderDialogBadge } from "./bar.js";
import { dialogMode } from "./field-outline.js";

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
  | { rows?: string[][]; list?: never; activate?: (field: Field, cx: Context) => void }
  | { list: PopupList; rows?: never; activate?: (at: number, cx: Context) => void }
) & {
  cancel?: (cx: Context) => void;
  editable?: (field: Field) => boolean;
  shortcut?: (event: KeyEvent, cx: Context) => boolean;
};

export function managed() {
  const state = shared("whistle");
  return shared("layout") === "main" && state?.sticky && state.enabled && !state.inert;
}

export function dialogBadge(typing = false, editable = false, fallback = "") {
  return managed() ? renderDialogBadge(dialogMode(typing), !typing && editable, theme()) : fallback;
}

export function dialogBorder(el: Element, typing: boolean, selected = true) {
  if (!selected || !managed()) return el;
  const { width, color } = dialogMode(typing);
  return el.border(width).border_color(color ?? theme().accent);
}

// Paint inside the row without changing its size or overriding the absolute
// positioning used by the palette and picker for scrolled results.
export function dialogOutline(el: Element, typing = false) {
  if (!managed()) return el;
  return el.child(dialogBorder(div().absolute().inset_0().rounded(6), typing));
}

const directions: Record<string, string> = { h: "left", j: "down", k: "up", l: "right" };

export function dialogKey(
  {
    key,
    key_char,
    modifiers: m = {},
    is_held,
  }: Omit<KeyEvent, "modifiers"> & { modifiers?: Partial<KeyEvent["modifiers"]> },
  typing = false,
) {
  if (m.control || m.alt || m.platform || m.function) return;
  if (key === "tab") return m.shift ? "previous" : "next";
  if (is_held && (key === "enter" || key === "i")) return;
  if (key.length !== 1) return m.shift ? undefined : key;
  if (typing || !managed()) return;
  // GPUI reports shifted punctuation in key_char, not necessarily in key.
  const char = key_char || (m.shift ? key.toUpperCase() : key);
  if (char === "G") return "last";
  if (char === "0" || char === "^") return "row-start";
  if (char === "$") return "row-end";
  if (!m.shift) return directions[key] ?? key;
}

export function listMotion(key: string | undefined) {
  return key !== undefined && ["up", "down", "first", "last", "row-start", "row-end"].includes(key);
}

export function listIndex(at: number, key: string | undefined, count: number) {
  if (key === "first" || key === "row-start") return 0;
  if (key === "last" || key === "row-end") return Math.max(0, count - 1);
  const delta = key === "up" ? -1 : key === "down" ? 1 : 0;
  return Math.max(0, Math.min(count - 1, at + delta));
}

// A two-button footer is one row. Vertical entry lands on its primary (right)
// button. Only explicit Tab traversal cycles through the entire form.
export function neighbor(rows: string[][], field: string, key: string) {
  const y = rows.findIndex((row) => row.includes(field));
  if (y < 0) return field;
  const row = rows[y];
  if (key === "first") return rows[0][0];
  if (key === "last") return rows.at(-1)!.at(-1)!;
  if (key === "row-start") return row[0];
  if (key === "row-end") return row.at(-1)!;
  if (key === "next" || key === "previous") {
    const fields = rows.flat();
    const step = key === "next" ? 1 : -1;
    return fields[(fields.indexOf(field) + step + fields.length) % fields.length];
  }
  if (key === "left" || key === "right") return row[row.indexOf(field) + (key === "left" ? -1 : 1)] ?? field;
  if (key === "up" || key === "down") return rows[y + (key === "down" ? 1 : -1)]?.at(-1) ?? field;
  return field;
}

// Utilities need the same selection guarantees as popups, without taking
// native focus. Keep one cursor per independently changing list.
export class ListSelection<T> {
  declare listIds?: unknown[] | null;
  declare identify: (item: T) => unknown;

  // Remember the *rendered* IDs, not just an index. A list can reorder
  // between paints (agent status, asynchronous menu items). Losing the row
  // leaves no selection until the user moves or explicitly resets the list.
  reconcile(items: T[], at: number, identify: (item: T) => unknown) {
    const previous = this.listIds?.[at];
    this.identify = identify;
    this.listIds = items.map((item) => identify(item));
    if (previous !== undefined) return this.listIds.indexOf(previous);
    return Math.min(at, Math.max(0, items.length - 1));
  }

  resetList() {
    this.listIds = null;
  }

  chosen(items: T[], at: number) {
    if (!this.listIds) return items[at];
    const id = this.listIds[at];
    return id === undefined ? undefined : items.find((item) => this.identify(item) === id);
  }
}

// Keep the anchor's mode, selection and Resize target untouched. The focused
// dialog handles the actual layout action, not a second copy of keys.json.
export class DialogKeys<Initial extends string | null = string, Item = never> extends ListSelection<Item> {
  declare field: string | Initial;
  declare handle: FocusHandle;
  declare inputs: Inputs;
  declare typing: boolean;
  declare pendingG: boolean;

  constructor(cx: Context, field: Initial, inputs: Inputs = {}, onFocus?: (field: string) => void) {
    super();
    this.handle = cx.focus_handle();
    this.field = field;
    this.inputs = inputs;
    this.typing = !!inputs[field!];
    this.handle.focus();
    for (const [name, input] of Object.entries(inputs)) {
      input.on("focus", (_e, cx) => {
        this.field = name;
        this.typing = true;
        this.pendingG = false;
        onFocus?.(name);
        cx.notify();
      });
    }
  }

  // Inputs can be mounted after their root. Never let a delayed retry take
  // the keyboard back from a user who has already entered Normal.
  autofocus(cx: Context, delay = 600) {
    const field = this.field;
    cx.timer.after(delay, () => {
      if (this.typing && this.field === field && this.handle.is_focused()) this.inputs[field!].focus();
    });
  }

  move(field: string | Initial, cx: Context) {
    this.pendingG = false;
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
          if (e.is_held) return;
          if (!this.pendingG) {
            this.pendingG = true;
            return;
          }
          key = "first";
        }
        this.pendingG = false;
        if (key === "i" && this.inputs[this.field!] && editable()) {
          this.inputs[this.field!].focus();
          cx.stop_propagation();
        } else onKey(key, cx, e);
      });
  }

  // Describe the controls rendered now. Forms move focus between field IDs;
  // a result list moves an independent cursor, even while typing in its filter.
  // Read that cursor at key time: repeats can arrive before another render.
  // Supply rows OR { count, index(), select(at, cx) } as list. activate gets
  // the field ID or list index. Only registered inputs can pass editable.
  popup(root: Element, { rows, list, activate, cancel, editable, shortcut }: Popup<string | Initial>) {
    const visible = () => !rows || rows.some((row) => row.includes(this.field!));
    const canEdit = () => visible() && (!editable || editable(this.field));
    const onKey = (key: string | undefined, cx: Context, event?: KeyEvent) => {
      if (key === "escape" && cancel) cancel(cx);
      else if (key === "enter" && !this.typing) {
        if (list) {
          const at = list.index();
          if (at >= 0 && at < list.count) activate?.(at, cx);
        } else if (visible()) activate?.(this.field, cx);
      } else if (list && (listMotion(key) || (list.page && (key === "pageup" || key === "pagedown")))) {
        const at = list.index();
        // Wrapping is an explicit exception for physical arrows, never j/k.
        const wrap = at >= 0 && list.wrapArrows && list.count && event?.key === key && (key === "up" || key === "down");
        const next =
          key === "pageup" || key === "pagedown"
            ? Math.max(0, Math.min(list.count - 1, at + (key === "pageup" ? -list.page! : list.page!)))
            : wrap
              ? (at + (key === "down" ? 1 : -1) + list.count) % list.count
              : listIndex(at, key, list.count);
        if (list.count && next !== at) {
          list.select(next, cx);
          cx.notify();
        }
      } else if (rows && !this.typing && key) {
        const next = neighbor(rows, this.field!, key);
        if (next !== this.field) this.move(next, cx);
      } else if (!event || !shortcut?.(event, cx)) return;
      cx.stop_propagation();
    };
    // Let the host handle overlay.close synchronously. Deferring it through
    // JS can swallow a motion dispatched immediately after Escape. The plain
    // Escape fallback above still works in a non-modal window.
    return this.bind(root, onKey, canEdit);
  }

  hint(fallback = "Esc", editable = true) {
    return dialogBadge(this.typing && editable, editable && !!this.inputs[this.field!], fallback);
  }
}
