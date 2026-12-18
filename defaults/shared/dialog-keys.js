import { div } from "gpui-kit";
import { shared, theme } from "herdr";
import { renderDialogBadge } from "./bar.js";
import { dialogMode } from "./field-outline.js";

export function managed() {
  const state = shared("whistle");
  return shared("layout") === "main" && state?.sticky && state.enabled && !state.inert;
}

export function dialogBadge(typing = false, editable = false, fallback = "") {
  return managed() ? renderDialogBadge(dialogMode(typing), !typing && editable, theme()) : fallback;
}

export function dialogBorder(el, typing, selected = true) {
  if (!selected || !managed()) return el;
  const { width, color } = dialogMode(typing);
  return el.border(width).border_color(color ?? theme().accent);
}

// Paint inside the row without changing its size or overriding the absolute
// positioning used by the palette and picker for scrolled results.
export function dialogOutline(el, typing = false) {
  if (!managed()) return el;
  return el.child(dialogBorder(div().absolute().inset_0().rounded(6), typing));
}

const directions = { h: "left", j: "down", k: "up", l: "right" };

export function dialogKey({ key, modifiers: m, is_held }, typing = false) {
  if (m.control || m.alt || m.platform || m.function || (m.shift && key !== "tab")) return;
  if (is_held && (key === "enter" || key === "i")) return;
  if (key === "tab") return m.shift ? "previous" : "next";
  if (key.length === 1) return !typing && managed() ? (directions[key] ?? key) : undefined;
  return key;
}

export function listIndex(at, key, count) {
  const delta = key === "up" ? -1 : key === "down" ? 1 : 0;
  return Math.max(0, Math.min(count - 1, at + delta));
}

// A two-button footer is one row. Vertical entry lands on its primary (right)
// button. Only explicit Tab traversal cycles through the entire form.
export function neighbor(rows, field, key) {
  const y = rows.findIndex((row) => row.includes(field));
  if (y < 0) return field;
  const row = rows[y];
  if (key === "next" || key === "previous") {
    const fields = rows.flat();
    const step = key === "next" ? 1 : -1;
    return fields[(fields.indexOf(field) + step + fields.length) % fields.length];
  }
  if (key === "left" || key === "right") return row[row.indexOf(field) + (key === "left" ? -1 : 1)] ?? field;
  if (key === "up" || key === "down") return rows[y + (key === "down" ? 1 : -1)]?.at(-1) ?? field;
  return field;
}

// Keep the anchor's mode, selection and Resize target untouched. The focused
// dialog handles the actual layout action, not a second copy of keys.json.
export class DialogKeys {
  constructor(cx, field, inputs = {}, onFocus) {
    this.handle = cx.focus_handle();
    this.field = field;
    this.inputs = inputs;
    this.typing = !!inputs[field];
    this.handle.focus();
    for (const [name, input] of Object.entries(inputs)) {
      input.on("focus", (_e, cx) => {
        this.field = name;
        this.typing = true;
        onFocus?.(name);
        cx.notify();
      });
    }
  }

  // Inputs can be mounted after their root. Never let a delayed retry take
  // the keyboard back from a user who has already entered Normal.
  autofocus(cx, delay = 600) {
    const field = this.field;
    cx.timer.after(delay, () => {
      if (this.typing && this.field === field && this.handle.is_focused()) this.inputs[field].focus();
    });
  }

  move(field, cx) {
    this.field = field;
    this.typing = false;
    this.handle.focus();
    cx.notify();
  }

  bind(root, onKey, editable = () => true) {
    const normal = (_e, cx) => this.move(this.field, cx);
    const traverse = (key) => (_e, cx) => {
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
        const key = dialogKey(e, this.typing);
        if (key === "i" && this.inputs[this.field] && editable()) {
          this.inputs[this.field].focus();
          cx.stop_propagation();
        } else onKey(key, cx, e);
      });
  }

  hint(fallback = "Esc", editable = true) {
    return dialogBadge(this.typing && editable, editable && !!this.inputs[this.field], fallback);
  }
}
