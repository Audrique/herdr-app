import { tabLabel, leadPanes } from "../shared/desktop/agent-labels.js";
import { programColors } from "../shared/appearance/program-colors.js";
import { programIcon } from "../shared/appearance/program-icon.js";
import { textOption } from "../shared/desktop/host-options.js";
import { fieldOutline, rowHover } from "../shared/input/field-outline.js";
import { selectedRows, VISUAL_ACCENT, VISUAL_BACKGROUND, VISUAL_SECONDARY } from "../shared/input/visual-lines.js";
import type { Context } from "gpui-kit";
import type { Theme } from "../../../frontend.js";
import type { SpaceInfo, TabInfo } from "herdr";
import { spaces, panes, run, openOverlay, shared, settings } from "herdr";
import { div, svg } from "gpui-kit";
import { h_flex } from "gpui-base";
import { TAB_HEIGHT } from "../geometry.js";
import type { stripGeometry } from "../geometry.js";
import { TabViewport } from "./viewport.js";

export function stop(_event: unknown, cx: Context) {
  cx.stop_propagation();
}

function activeTabs(owner: string | undefined) {
  return spaces().find((space) => space.active && space.id === owner)?.tabs ?? [];
}

export class TabRow {
  readonly viewport = new TabViewport();
  private readonly hover?: ReturnType<typeof rowHover>;
  pressed?: string;

  constructor(managed: boolean) {
    if (managed) {
      this.hover = rowHover("tabs", "nix-whistle.tab-hover");
    }
  }

  items(
    t: Theme,
    space: SpaceInfo | undefined,
    { compact, narrowTab, tabWidth }: ReturnType<typeof stripGeometry>,
    rowWidth: number | undefined,
    cx: Context,
  ) {
    const shown = space?.tabs ?? [];
    const selection = textOption("selectionField") === "tabs" ? shared("whistle")?.visual : undefined;
    const visual = selection?.kind === "tab" && selection.focused === space?.id ? selection : undefined;
    const marked = visual && new Set(selectedRows(visual));
    const selected = visual?.rows[visual.cursor] ?? shown.find((tab) => tab.active)?.id;

    this.viewport.update(
      shown.map((tab) => tab.id),
      selected,
      rowWidth,
      cx,
    );
    this.hover?.retain((id) => shown.some((c) => c.id === id && !c.settled));
    const outline = fieldOutline(textOption("selectionField"), selected, visual && VISUAL_ACCENT);
    const allPanes = panes();
    const leads = leadPanes(allPanes);
    // A full-screen program that paints its own background (black, say) fills the sheet under the
    // active tab: the tab takes that color too, so it still reads as part of the sheet.
    const currentTab = shown.find((tab) => tab.active)?.id;
    const onSheet = allPanes.filter((p) => p.tab === currentTab);
    const sheet = programColors(
      (onSheet.find((p) => p.zoomed) ?? (onSheet.length === 1 ? onSheet[0] : null))?.program_background,
    );
    const sheetColor = sheet?.background;
    const sheetInk = sheet?.foreground;
    const closeInk = sheet?.dim;
    const foot = (side: string) =>
      svg(`mods/sheet-tabs/foot-${side}.svg`)
        .size(9)
        .absolute()
        .bottom(0)
        .text_color(sheetColor ?? t.background);

    return shown.map((c: TabInfo, i: number) => {
      const live = () => activeTabs(space?.id).find((tab) => tab.id === c.id);
      const lead = leads.get(c.id);
      const name = tabLabel(c, lead);
      const programSheet = c.active && sheetColor;
      const ink = c.active ? (sheetInk ?? t.foreground) : t.muted;
      const pic = programIcon(lead?.program, 14, ink);
      const squeeze = c.active && narrowTab;
      const tab = h_flex()
        .id(`tab-${c.id}`)
        .h(TAB_HEIGHT)
        .px(squeeze ? 4 : 13)
        .gap(squeeze ? 4 : 7)
        .rounded_t(9)
        .items_center()
        .flex_none()
        .text_size(12.5)
        .when(c.active, (el) =>
          el
            .bg(sheetColor ?? t.background)
            .font_medium()
            .when(Number.isFinite(tabWidth), (tab) =>
              tab.max_w(Math.max(0, tabWidth - (compact ? 0 : 18))).tooltip(name),
            ),
        )
        .when(!!marked?.has(c.id), (el) => el.bg(VISUAL_BACKGROUND))
        .when(!programSheet, (el) => el.hover((s) => s.bg(t.hover)))
        .map((el) => this.hover?.track(el, c.id) ?? el)
        .text_color(ink)
        .on_mouse_down("left", (e, cx) => {
          cx.stop_propagation();

          if (!live()) {
            return;
          }
          this.pressed = c.id;
          if (e.click_count === 2) {
            run("tab.rename", { id: c.id });
          }
        })
        .on_mouse_up("left", () => {
          const from = this.pressed;

          this.pressed = undefined;
          const tabs = activeTabs(space?.id);
          const target = tabs.findIndex((tab) => tab.id === c.id);
          if (target < 0) {
            return;
          }
          if (!from || from === c.id) {
            run("tab.select", { id: c.id });
          } else if (tabs.some((tab) => tab.id === from)) {
            run("tab.move", { id: from, index: target + 1 });
          }
        })
        .on_mouse_down("right", (_e, cx) => {
          cx.stop_propagation();
          if (!space || !live()) {
            return;
          }
          openOverlay({
            mod: "menu",
            kind: "popup",
            width: 200,
            props: { tab: "tab", target: { id: c.id, space: space.id } },
          });
        })
        .children(
          pic
            ? [
                div()
                  .flex_none()
                  .opacity(c.active ? 1 : 0.6)
                  .child(pic),
              ]
            : [],
        )
        .child(div().min_w(0).max_w(170).truncate().child(name))
        .when(!squeeze && Boolean(c.zoomed), (el) =>
          el.child(svg("mods/pane/unzoom.svg").size(12).flex_none().text_color(t.accent)),
        )
        .when(!squeeze && c.status === "working", (el) =>
          el.child(svg("mods/workspace-chrome/spinner.svg").size(12).flex_none().text_color(t.working).spin(900)),
        )
        .children(
          !squeeze && (c.status === "blocked" || c.status === "done") ? [div().size(6).rounded(3).bg(t[c.status])] : [],
        )
        .when(c.active && !squeeze, (el) =>
          el.child(
            div()
              .id(`close-${c.id}`)
              .flex_none()
              .text_color(closeInk ?? t.dim)
              .hover((s) => s.text_color(ink))
              .accessibility_label("Close tab")
              .tooltip("Close tab")
              .on_mouse_down("left", stop)
              .on_click((_e, cx) => {
                cx.stop_propagation();

                if (live()?.active) {
                  run("tab.close", { id: c.id });
                }
              })
              .child(svg("mods/pane/close.svg").size(12)),
          ),
        );
      return h_flex()
        .id(`tab-slot-${c.id}`)
        .relative()
        .h(TAB_HEIGHT)
        .items_start()
        .flex_none()
        .when(c.active && !compact, (el) => el.px(9))

        .on_size_change((size, cx) =>
          this.viewport.resize(cx, { id: c.id, index: i, width: size.width / settings().zoom }),
        )
        .child(outline(tab, c.id, 9, marked?.has(c.id) ? VISUAL_SECONDARY : undefined))
        .when(c.active && !compact, (el) => el.child(foot("left").left(0)))
        .when(c.active && !compact, (el) => el.child(foot("right").right(0)));
    });
  }
}
