import type { Element } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { ScrollHandle } from "gpui-base";
import type { DialogKeys } from "./dialog-keys.js";
import { dialogOutline } from "./dialog-keys.js";
import { dismiss } from "../desktop/host-options.js";
import { div, svg } from "gpui-kit";
import { h_flex, v_flex } from "gpui-base";

export interface MenuItem {
  id: string;
  label: string;
  icon: string;
  hint?: string;
  checked?: boolean;
  separated?: boolean;
  action(): void;
}

interface Selection {
  at: number;
  keys: DialogKeys<string, MenuItem>;
  scroll?: ScrollHandle;
}

export function icon(name: string, size: number) {
  return svg(`mods/workspace-chrome/${name}.svg`).size(size).flex_none();
}

// Discovery can change the visible actions between a paint and a click.
// Resolve the ID that was drawn against fresh actions for both input paths.
export function popupMenu(state: Selection, root: Element, t: Theme, items: () => Array<MenuItem>, title?: string) {
  const menu = items();
  const { keys, scroll } = state;
  const at = keys.reconcile(menu, state.at, (item) => item.id);
  if (at >= 0 && at !== state.at) {
    scroll?.scroll_to_item(at);
  }
  state.at = at;
  const choose = (index: number) => keys.chosen(items(), index)?.action();
  const body = keys
    .popup(root, {
      list: {
        count: menu.length,
        index: () => state.at,
        select: (index: number) => {
          state.at = index;
          scroll?.scroll_to_item(index);
        },
      },
      activate: choose,
      cancel: dismiss,
    })
    .w_full()
    .min_h(0)
    .p(5)
    .bg(t.popover)
    .text_size(12.8)
    .children(title ? [h_flex().px(8).pt(4).pb(6).text_size(11).text_color(t.dim).child(title)] : [])
    .child(
      v_flex()
        .min_h(0)
        .map((el) =>
          scroll && menu.length > 9 ? el.h(280).overflow_y_scrollbar().mode("hover").track_scroll(scroll) : el,
        )
        .children(
          menu.map((item, i) => {
            const row = h_flex()
              .id(`menu-item-${item.id}`)
              .h(31)
              .px(8)
              .gap(9)
              .rounded(7)
              .items_center()
              .flex_none()
              .text_color(t.foreground)
              .when(i === state.at, (el) => dialogOutline(el.bg(t.selected)))
              .hover((s) => s.bg(t.hover))
              .cursor_pointer()
              .on_click(() =>
                items()
                  .find((current) => current.id === item.id)
                  ?.action(),
              )
              .child(icon(item.icon, 14).text_color(t.muted))
              .child(div().flex_1().truncate().child(item.label))
              .children(item.hint ? [div().flex_none().text_size(11).text_color(t.dim).child(item.hint)] : [])
              .when(!!item.checked, (el) => el.child(icon("check", 14)));
            return item.separated ? v_flex().flex_none().child(div().mx(7).my(4).h(1).bg(t.border)).child(row) : row;
          }),
        ),
    );
  return keys.frame(body, {
    label: [
      ["vertical", "Move"],
      ["pick", "Select"],
    ],
  });
}
