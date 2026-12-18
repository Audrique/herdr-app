import { View, div } from "gpui-kit";
import { DialogKeys, dialogOutline, listIndex } from "./dialog-keys.js";
import { v_flex, h_flex, ScrollHandle } from "gpui-base";
import { run, props, closeOverlay, theme } from "herdr";

export default class History extends View {
  init(_props, cx) {
    this.keys = new DialogKeys(cx, "actions");
    this.scroll = ScrollHandle.new();
    this.at = 0;
  }

  render() {
    const t = theme();
    const { rows = [], overlay } = props() ?? {};
    const undo = (entry) => {
      closeOverlay(overlay);
      run("app.undo", { entry });
    };
    const available = rows.filter((row) => row.enabled);
    const selected = available[this.at];
    const row = ({ id, title, action, enabled }) =>
      h_flex()
        .flex_none()
        .h(34)
        .items_center()
        .gap(10)
        .when(id === selected?.id, (el) => dialogOutline(el.bg(t.selected)))
        .child(div().flex_1().min_w(0).truncate().text_color(t.foreground).child(title))
        .child(
          div()
            .id(`action-${id}`)
            .px(10)
            .py(4)
            .rounded(6)
            .text_color(t.dim)
            .when(enabled, (el) =>
              el
                .cursor_pointer()
                .bg(t.raised)
                .text_color(t.accent)
                .hover((s) => s.opacity(0.8))
                .on_click(() => undo(id)),
            )
            .child(action),
        );
    return this.keys
      .bind(v_flex().id("history"), (key, cx) => {
        if (key === "enter") return selected ? undo(selected.id) : closeOverlay(overlay);
        if (!selected) return;
        this.at = listIndex(this.at, key, available.length);
        this.scroll.scroll_to_item(rows.indexOf(available[this.at]));
        cx.notify();
      })
      .size_full()
      .min_h(0)
      .p(18)
      .gap(10)
      .rounded(8)
      .bg(t.popover)
      .text_size(13)
      .text_color(t.muted)
      .child(
        h_flex()
          .items_center()
          .child(div().flex_1().font_semibold().text_size(16).text_color(t.foreground).child("Recent actions"))
          .child(this.keys.hint(""))
          .child(
            div()
              .id("dismiss")
              .px(8)
              .py(4)
              .cursor_pointer()
              .on_click(() => closeOverlay(overlay))
              .child("Close · Esc")
              .when(!selected, dialogOutline),
          ),
      )
      .child("This window · newest first. Ended processes cannot be restored.")
      .child(
        v_flex()
          .id("actions")
          .flex_1()
          .min_h(0)
          .overflow_y_scrollbar()
          .track_scroll(this.scroll)
          .children(rows.length ? rows.map(row) : [div().child("No management actions yet.")]),
      )
      .child(
        div()
          .truncate()
          .text_size(12)
          .child(selected ? `Enter: ${selected.action} · ${selected.title}` : "No undo available"),
      );
  }
}
