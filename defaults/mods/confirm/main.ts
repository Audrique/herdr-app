// Asks before something destructive, e.g. "Close space?". Opened as a
// dialog with props { title, detail, command: { name, args } }.
// Enter confirms (runs the command), Esc cancels.

import type { AsyncContext, Color } from "gpui-kit";
import type { Click } from "../../frontend.js";
import { DialogKeys, dialogOutline } from "./dialog-keys.js";
import { View, div } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { run, props, closeOverlay, theme } from "herdr";

export default class Confirm extends View {
  declare keys: DialogKeys;

  init(_props: unknown, cx: AsyncContext) {
    this.keys = new DialogKeys(cx, "yes");
  }

  yes() {
    const p = props();
    closeOverlay(p.overlay);
    run(p.command.name, p.command.args ?? {});
  }

  render() {
    const t = theme();
    const p = props() ?? {};
    const cancel = () => closeOverlay(p.overlay);
    const button = (id: string, label: string, bg: Color, fg: Color, onClick: Click) =>
      h_flex()
        .id(id)
        .h(32)
        .px(14)
        .items_center()
        .rounded(8)
        .border_1()
        .border_color(id === "no" ? t.input : bg)
        .bg(bg)
        .text_color(fg)
        .when(this.keys.field === id, (el) => dialogOutline(el.bg(t.selected).text_color(t.foreground)))
        .cursor_pointer()
        .hover((s) => s.opacity(0.88))
        .on_click(onClick)
        .child(label);
    const body = this.keys
      .popup(v_flex().id("confirm"), {
        rows: [["no", "yes"]],
        activate: (field) => (field === "yes" ? this.yes() : cancel()),
        cancel,
      })
      .size_full()
      .min_h(0)
      .p(18)
      .gap(12)
      .rounded(8)
      .bg(t.popover)
      .text_size(13)
      .child(
        h_flex()
          .items_center()
          .child(
            div()
              .flex_1()
              .text_size(15)
              .font_semibold()
              .text_color(t.foreground)
              .child(p.title ?? "Are you sure?"),
          ),
      )
      .child(
        div()
          .flex_1()
          .min_h(0)
          .overflow_y_scrollbar()
          .text_color(t.muted)
          .child(p.detail ?? ""),
      )
      .child(
        h_flex()
          .justify_end()
          .gap(8)
          .text_size(12)
          .child(button("no", "Cancel", t.raised, t.foreground, cancel))
          .child(button("yes", "Confirm", t.solid, t.solid_foreground, () => this.yes())),
      );
    return this.keys.frame(body, { fill: true, label: "h/l  Move · Enter  Select · Esc  Cancel" });
  }
}
