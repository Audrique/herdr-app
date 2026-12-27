import type { Context } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { TabInfo } from "herdr";
import { div, svg } from "gpui-kit";
import { ScrollHandle, v_flex } from "gpui-base";
import { spaces, panes, run } from "herdr";
import { dismiss } from "./shared/desktop/host-options.js";
import { tabLabel, leadPanes } from "./shared/desktop/agent-labels.js";
import { programIcon } from "./shared/appearance/program-icon.js";
import { PopupList } from "./shared/input/popup-menu.js";

export function tabOverflow(cx: Context, hidden: Array<string>) {
  const ids = new Set(hidden);
  const list = new PopupList<TabInfo>(cx, "tabs", "nearest");
  list.scroll = ScrollHandle.new();
  return (t: Theme) => {
    const leads = leadPanes(panes());
    return list.render(v_flex().id("hidden-tabs"), t, {
      prefix: "hidden-tab",
      title: "More tabs",
      wrapArrows: true,
      items: () => (spaces().find((s) => s.active)?.tabs ?? []).filter((tab) => ids.has(tab.id)),
      activate(tab) {
        dismiss();
        run("tab.select", { id: tab.id });
      },
      row(el, tab) {
        const lead = leads.get(tab.id);
        const pic = programIcon(lead?.program, 14, t.muted);
        return el
          .child(
            div()
              .size(14)
              .flex_none()
              .children(pic ? [pic] : []),
          )
          .child(div().flex_1().min_w(0).truncate().child(tabLabel(tab, lead)))
          .when(tab.status === "working", (el) =>
            el.child(svg("mods/workspace-chrome/spinner.svg").size(12).flex_none().text_color(t.working).spin(900)),
          )
          .children(
            tab.status === "blocked" || tab.status === "done"
              ? [div().size(6).rounded(3).flex_none().bg(t[tab.status])]
              : [],
          );
      },
    });
  };
}
