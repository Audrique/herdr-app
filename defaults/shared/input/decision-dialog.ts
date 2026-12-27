import type { Theme } from "../../frontend.js";
import { dismiss } from "../desktop/host-options.js";
import type { DialogKeys, DialogScroll } from "./dialog-keys.js";
import { dialogOutline } from "./dialog-keys.js";
import { div } from "gpui-kit";
import { h_flex, v_flex } from "gpui-base";

interface Decision {
  id: string;
  title: string;
  input?: string;
  cancel: string;
  accept?: { id: string; label: string; run: () => void };
  scroll?: DialogScroll;
}

export function decisionDialog(keys: DialogKeys, t: Theme, { id, title, input, cancel, accept, scroll }: Decision) {
  const actions = [{ id: cancel, label: "Cancel", run: dismiss }];
  if (accept) {
    actions.push(accept);
  }
  const row = actions.map((action) => action.id);
  const body = keys
    .popup(v_flex().id(id), {
      rows: input ? [[input], row] : [row],
      activate: (field) => (field === input ? accept : actions.find((a) => a.id === field))?.run(),
      cancel: dismiss,
      scroll,
    })
    .min_h(0)
    .p(18)
    .bg(t.popover)
    .text_color(t.foreground)
    .child(h_flex().items_center().child(div().flex_1().text_size(15).font_semibold().child(title)));
  const footer = h_flex()
    .justify_end()
    .gap(8)
    .children(
      actions.map(({ id, label, run }) =>
        h_flex()
          .id(id)
          .h(32)
          .px(14)
          .items_center()
          .rounded(8)
          .border_1()
          .border_color(id === cancel ? t.input : t.solid)
          .bg(id === cancel ? t.raised : t.solid)
          .text_color(id === cancel ? t.foreground : t.solid_foreground)
          .when(keys.field === id, (el) => dialogOutline(el.bg(t.selected).text_color(t.foreground)))
          .cursor_pointer()
          .hover((el) => el.opacity(0.88))
          .on_click(run)
          .child(label),
      ),
    );
  return { body, footer };
}
