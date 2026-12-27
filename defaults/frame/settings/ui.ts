import type { Context, Element, Color } from "gpui-kit";
import type { ControlAction as Click, DialogKeys } from "./shared/input/dialog-keys.js";
import type { Theme } from "../../frontend.js";
import type { SettingsStore } from "./store.js";
import { div, svg } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { dialogOutline } from "./shared/input/dialog-keys.js";

export const MONO = "JetBrains Mono";

export class SettingsUI {
  readonly keys: DialogKeys;
  readonly store: SettingsStore;
  constructor(keys: DialogKeys, store: SettingsStore) {
    this.keys = keys;
    this.store = store;
  }

  notice(t: Theme, message: string) {
    return div().text_size(12.5).text_color(t.danger).child(message);
  }

  confirmStrip(t: Theme, id: string, message: string | null, cancel: Click, confirm: Click, field?: string) {
    return h_flex()
      .id(id)
      .w_full()
      .gap(12)
      .justify_between()
      .items_center()
      .flex_wrap()
      .child(
        message
          ? div()
              .flex_grow(1)
              .flex_basis(185)
              .min_w(0)
              .text_size(12)
              .line_height("17px")
              .text_color(t.muted)
              .child(message)
          : div().flex_grow(1),
      )
      .child(
        h_flex()
          .flex_none()
          .gap(8)
          .items_center()
          .child(this.button(t, id + "-cancel", "Cancel", cancel).when(field === "cancel", dialogOutline))
          .child(this.button(t, id + "-confirm", "Confirm", confirm, "confirm").when(field === "save", dialogOutline)),
      );
  }

  heading(t: Theme, title: string, hint?: string | number) {
    return h_flex()
      .items_center()
      .justify_between()
      .gap(8)
      .flex_wrap()
      .px(2)
      .pb(6)
      .child(div().text_size(12).line_height("16px").font_medium().text_color(t.dim).child(title))
      .when(hint !== undefined, (el) => el.child(div().text_size(11.5).text_color(t.dim).child(String(hint))));
  }

  caption(t: Theme, text: string) {
    return div().px(2).pt(8).text_size(12).line_height("17px").text_color(t.muted).child(text);
  }

  rows(t: Theme, rows: Array<Element>) {
    return v_flex()
      .w_full()
      .children(rows.map((row, i) => (i ? row.border_t(1).border_color(t.subtleBorder) : row)));
  }

  card(t: Theme, rows: Array<Element>) {
    return this.rows(t, rows).rounded(8).border_1().border_color(t.subtleBorder).bg(t.card);
  }

  group(t: Theme, title: string, rows: Array<Element>, caption?: string | null, hint?: string | number) {
    return v_flex()
      .w_full()
      .child(this.heading(t, title, hint))
      .child(this.card(t, rows))
      .map((el) => (caption ? el.child(this.caption(t, caption)) : el));
  }

  pill(t: Theme, label: string, tone = "muted") {
    const color = tone === "accent" ? t.accent : tone === "warn" ? t.working : t.muted;
    const bg: Color = tone === "warn" ? `${t.working}1a` : tone === "accent" ? `${t.accent}1a` : t.control;
    return div().flex_none().px(6).py(1).rounded(4).bg(bg).text_size(10.5).font_medium().text_color(color).child(label);
  }

  iconBox(t: Theme, name: string) {
    const dir = name === "smartphone" ? "frame/settings/" : "mods/workspace-chrome/";
    return div()
      .size(20)
      .flex_none()
      .flex()
      .items_center()
      .justify_center()
      .child(
        svg(dir + name + ".svg")
          .size(15)
          .text_color(t.dim),
      );
  }

  row(
    t: Theme,
    title: string | Element,
    about: Element | string | null | undefined,
    control?: Element | string | null,
    errorKey?: string,
  ) {
    const error = errorKey ? this.store.errors[errorKey] : undefined;
    return h_flex()
      .w_full()
      .min_h(44)
      .px(14)
      .py(9)
      .gap(12)
      .items_center()
      .flex_wrap()
      .child(
        v_flex()
          .flex_grow(1)
          .flex_basis(130)
          .min_w(0)
          .gap(2)
          .child(div().text_size(13).font_medium().text_color(t.foreground).child(title))
          .map((el) =>
            about ? el.child(div().text_size(11.5).line_height("16px").text_color(t.muted).child(about)) : el,
          )
          .map((el) => (error ? el.child(this.notice(t, error)) : el)),
      )
      .map((el) => (control ? el.child(div().flex_none().max_w_full().child(control)) : el));
  }

  button(t: Theme, id: string, label: string, onClick: Click | undefined, kind = "secondary") {
    const primary = kind === "primary";
    const danger = kind === "danger";
    const confirm = kind === "confirm";
    return div()
      .id(id)
      .flex_none()
      .px(10)
      .h(26)
      .rounded(6)
      .flex()
      .items_center()
      .justify_center()
      .text_size(12)
      .font_medium()
      .whitespace_nowrap()
      .when(primary, (el) =>
        el
          .bg(t.solid ?? t.foreground)
          .text_color(t.solid_foreground ?? t.canvas)
          .font_semibold(),
      )
      .when(confirm, (el) => el.bg(t.dangerFill).text_color("#ffffff").font_semibold())
      .when(danger, (el) => el.text_color(t.danger))
      .when(kind === "secondary", (el) => el.border_1().border_color(t.border).bg(t.control).text_color(t.foreground))
      .map((el) =>
        onClick
          ? el
              .role("button")
              .cursor_pointer()
              .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
              .hover((s) => (primary || confirm ? s.opacity(0.88) : s.bg(danger ? `${t.blocked}16` : t.controlHover)))
              .map(this.keys.control(id, onClick))
          : el.opacity(0.6),
      )
      .child(label);
  }

  primaryButton(t: Theme, id: string, label: string, onClick: Click | undefined) {
    return this.button(t, id, label, onClick, "primary");
  }

  toggle(t: Theme, id: string, on: boolean, onClick: Click | undefined) {
    return div()
      .id(id)
      .w(36)
      .h(20)
      .rounded_full()
      .p(2)
      .flex()
      .bg(on ? t.accent : t.switchOff)
      .when(on, (el) => el.justify_end())
      .map((el) =>
        onClick
          ? el
              .cursor_pointer()
              .map(this.keys.control(id, onClick))
              .when(!on, (track) => track.hover((s) => s.bg(t.switchOffHover)))
          : el.opacity(0.55),
      )
      .child(
        div()
          .size(16)
          .rounded_full()
          .bg(on ? t.accent_foreground : "#ffffff"),
      );
  }

  segmented<T extends string | null>(
    t: Theme,
    id: string,
    options: Array<[T, string]>,
    current: T,
    select: (value: T, cx: Context) => void,
  ) {
    return h_flex()
      .p(2)
      .gap(2)
      .rounded(8)
      .border_1()
      .border_color(t.subtleBorder)
      .bg(t.rail)
      .children(
        options.map(([value, label]) => {
          const selected = current === value;
          return div()
            .id(`${id}-${label}`)
            .px(10)
            .h(24)
            .flex()
            .items_center()
            .rounded(6)
            .text_size(12.5)
            .font_medium()
            .text_color(selected ? t.foreground : t.muted)
            .cursor_pointer()
            .when(selected, (el) => el.bg(t.control).border_1().border_color(t.border))
            .hover((s) => s.bg(t.controlHover).text_color(t.foreground))
            .map(this.keys.control(`${id}-${label}`, (_e, cx) => select(value, cx)))
            .child(label);
        }),
      );
  }
}
