import type { Context, Element } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { ScrollHandle } from "gpui-base";
import { DialogKeys, dialogOutline } from "./dialog-keys.js";
import { ListSelection } from "./selection.js";
import { dismiss } from "../desktop/host-options.js";
import { div, svg } from "gpui-kit";
import { h_flex, v_flex } from "gpui-base";

const ROW_HEIGHT = 31;
const VISIBLE_ROWS = 9;

interface PopupRows<T> {
  prefix: string;
  title?: string;
  wrapArrows?: boolean;
  items: () => Array<T>;
  activate: (item: T) => void;
  row: (el: Element, item: T) => Element;
}

export class PopupList<T extends { id: string }> {
  at = 0;
  scroll?: ScrollHandle;
  private readonly keys: DialogKeys;
  private readonly selection: ListSelection<T>;

  constructor(cx: Context, field: string, missing: "clear" | "nearest" = "clear") {
    this.keys = new DialogKeys(cx, field);
    this.selection = new ListSelection<T>((item) => item.id, missing);
  }

  private select(at: number) {
    this.at = at;
    if (at >= 0) {
      this.scroll?.scroll_to_item(at);
    }
  }

  render(root: Element, t: Theme, { prefix, title, wrapArrows, items, activate, row }: PopupRows<T>) {
    const rows = items();
    const at = this.selection.reconcile(rows, this.at);
    if (!rows.length) {
      dismiss();
      return div();
    }
    if (at !== this.at) {
      this.select(at);
    }
    const choose = (clicked?: string) => {
      const current = this.selection.pick(items(), clicked ?? this.at);
      if (current) {
        activate(current.item);
      }
    };
    const { scroll } = this;
    const list = v_flex()
      .id(prefix + "-list")
      .min_h(0)
      .map((el) =>
        scroll && rows.length > VISIBLE_ROWS
          ? el
              .h(VISIBLE_ROWS * ROW_HEIGHT)
              .overflow_y_scrollbar()
              .mode("hover")
              .track_scroll(scroll)
          : el,
      )
      .children(
        rows.map((item, index) =>
          row(
            h_flex()
              .id(prefix + "-" + item.id)
              .h(ROW_HEIGHT)
              .px(8)
              .gap(9)
              .rounded(7)
              .items_center()
              .flex_none()
              .text_color(t.foreground)
              .when(index === at, (el) => dialogOutline(el.bg(t.selected)))
              .hover((s) => s.bg(t.hover))
              .cursor_pointer()
              .on_click(() => choose(item.id)),
            item,
          ),
        ),
      );
    const body = this.keys
      .popup(root, {
        list: { count: rows.length, index: () => this.at, wrapArrows, select: (next) => this.select(next) },
        activate: () => choose(),
        cancel: dismiss,
      })
      .w_full()
      .min_h(0)
      .p(5)
      .bg(t.popover)
      .text_size(12.8)
      .children(title ? [h_flex().flex_none().px(8).pt(4).pb(6).text_size(11).text_color(t.dim).child(title)] : [])
      .child(list);
    return this.keys.frame(body, {
      label: [
        ["vertical", "Move"],
        ["pick", "Select"],
      ],
    });
  }
}

export interface MenuItem {
  id: string;
  label: string;
  icon: string;
  hint?: string;
  checked?: boolean;
  separated?: boolean;
  action(): void;
}

export function icon(name: string, size: number) {
  return svg(`mods/workspace-chrome/${name}.svg`).size(size).flex_none();
}

export function popupMenu(
  list: PopupList<MenuItem>,
  root: Element,
  t: Theme,
  items: () => Array<MenuItem>,
  title?: string,
) {
  return list.render(root, t, {
    prefix: "menu-item",
    title,
    items,
    activate: (item) => item.action(),
    row(el, item) {
      const row = el
        .child(icon(item.icon, 14).text_color(t.muted))
        .child(div().flex_1().min_w(0).truncate().child(item.label))
        .children(item.hint ? [div().flex_none().text_size(11).text_color(t.dim).child(item.hint)] : [])
        .when(!!item.checked, (el) => el.child(icon("check", 14)));
      return item.separated ? v_flex().flex_none().child(div().mx(7).my(4).h(1).bg(t.border)).child(row) : row;
    },
  });
}
