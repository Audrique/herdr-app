import { strings } from "./shared/desktop/options.js";
import { blockOptions, textOption } from "./shared/desktop/host-options.js";
import type { Context, AsyncContext, Element } from "gpui-kit";
import type { Theme, Click } from "../../frontend.js";
import { View, div, svg, PathBuilder, Background } from "gpui-kit";
import { Button, h_flex } from "gpui-base";
import { spaces, checking, nextCommand, run, openOverlay, theme, window, shared, layout, settings } from "herdr";
import { fieldOutline } from "./shared/input/field-outline.js";
import { availableUtilities } from "./shared/whistle/utilities.js";
import { tabOverflow } from "./overflow.js";
import { SIDEBAR, findNode, rememberWidth, toggleSidebar } from "./shared/desktop/sidebar.js";
import { TAB_HEIGHT, stripGeometry } from "./geometry.js";
import { TabRow, stop } from "./row/items.js";
import { UtilityStrip } from "./panels/strip.js";

export default class Tabs extends View {
  declare overflow?: (t: Theme) => Element;
  declare row: TabRow;
  declare rowWidth?: number;
  readonly utilities = new UtilityStrip();

  init(_props: unknown, cx: AsyncContext) {
    // Opened as the popup listing tabs scrolled out of view.
    const { hidden } = blockOptions();
    if (strings(hidden)) {
      this.overflow = tabOverflow(cx, hidden);
      return;
    }

    const managed = !checking() && textOption("selectionField") === "tabs";
    this.row = new TabRow(managed);
    if (managed) {
      cx.spawn(async (cx) => {
        for (;;) {
          this.utilities.navigate(await nextCommand(), cx);
        }
      });
    }
  }

  render(cx: Context) {
    const t = theme();
    if (this.overflow) {
      return this.overflow(t);
    }
    const space = spaces().find((p) => p.active);
    const root = layout(),
      sidebar = findNode(root, SIDEBAR.id),
      w = window();
    rememberWidth(sidebar);
    // With the sidebar gone the sheet would touch the window's edge: give it the same margin as on the right.
    const leftMargin = findNode(root, "sheet-left-margin");
    if (leftMargin && Boolean(leftMargin.hidden) === Boolean(sidebar?.hidden)) {
      run(sidebar?.hidden ? "layout.show" : "layout.hide", { id: "sheet-left-margin" });
    }
    const panel = findNode(root, "panel"),
      body = findNode(root, "panel-body");
    const controls = availableUtilities(w?.platform, body);
    const enabled = controls.map(({ id }) => id);

    const geometry = stripGeometry(w, root, sidebar, this.rowWidth, settings().zoom, controls);
    const { windows, compact, left, right, panelIcons, iconWidth, panelLabels, showHeading, headingWidth } = geometry;
    const items = this.row.items(t, space, geometry, this.rowWidth, cx);
    const { viewport } = this.row;
    const { left: hiddenLeft, right: hiddenRight } = viewport.edges;
    const frame = this.utilities.update(space, panel, body, enabled, panelIcons && controls.length > 0, cx);

    const button = (id: string, icon: Element, label: string, action: Click, round = false, size = round ? 22 : 28) =>
      div()
        .id(id)
        .size(size)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(round ? size / 2 : 6)
        .when(round, (el) => el.bg(t.raised))
        .text_color(t.muted)
        .hover((s) => s.bg(t.hover).text_color(t.foreground))
        .accessibility_label(label)
        .tooltip(label)
        .on_mouse_down("left", stop)
        .on_click(action)
        .child(icon);
    // How many tabs are off that side; a click lists them.
    const more = (side: string, hidden: Array<string>) =>
      div()
        .h(TAB_HEIGHT)
        .self_end()
        .flex_none()
        .flex()
        .items_center()
        .when(side === "left", (el) => el.mr(4))
        .when(side === "right", (el) => el.ml(4).mr(6))
        .child(
          h_flex()
            .id(`more-${side}`)
            .h(22)
            .px(7)
            .items_center()
            .rounded(11)
            .text_size(11.5)
            .font_medium()
            .bg(t.raised)
            .text_color(t.muted)
            .hover((s) => s.bg(t.hover).text_color(t.foreground))
            .accessibility_label(`${hidden.length} more tabs`)
            .tooltip(`${hidden.length} more`)
            .on_mouse_down("left", stop)
            .on_click(() =>
              openOverlay({
                mod: "sheet-tabs",
                kind: "popup",
                width: 220,
                height: 342,
                props: { hidden },
              }),
            )
            .child(side === "left" ? `‹ ${hidden.length}` : `${hidden.length} ›`),
        );
    const rect = PathBuilder.fill()
      .move_to("0%", "0%")
      .line_to("100%", "0%")
      .line_to("100%", "100%")
      .line_to("0%", "100%")
      .close()
      .build();
    const fade = (side: string) =>
      div()
        .absolute()
        .top(0)
        .h_full()
        .w(36)
        .when(side === "left", (el) => el.left(0))
        .when(side === "right", (el) => el.right(0))
        .child(
          globalThis.window
            .paint_path(rect, Background.linear_gradient(side === "left" ? 270 : 90, `${t.chrome}00`, t.chrome))
            .absolute()
            .top(0)
            .left(0)
            .size_full(),
        );
    const highlight = fieldOutline("utilities", this.utilities.selected);
    const shortcuts = shared("whistle")?.utilityShortcuts;
    const panelButton = (id: string, label: string, icon: string) => {
      const on = frame.open === id;
      const tint = id === "prs" && space ? shared("prs.session-colors")?.[space.id] : undefined;
      const shortcut = shortcuts?.[id];
      return highlight(
        h_flex()
          .id(`panel-${id}`)
          .h(28)
          .px(panelLabels ? 9 : (iconWidth - 14) / 2)
          .gap(6)
          .flex_none()
          .items_center()
          .rounded(7)
          .accessibility_label(label)
          .when(!!shortcut || !panelLabels, (el) => el.tooltip(shortcut ? `${label}  ·  ${shortcut}` : label))
          .text_size(12.5)
          .when(on, (el) => el.bg(t.selected))
          .text_color(on ? t.foreground : t.muted)
          .hover((s) => s.bg(t.hover))
          .on_mouse_down("left", stop)
          .on_click((_e, cx) => this.utilities.click(frame, id, cx))
          .child(tint ? svg(icon).size(14).text_color(t[tint]) : svg(icon).size(14))
          .when(panelLabels, (el) => el.child(label)),
        id,
        7,
      );
    };
    const windowIcon = (name: string) => svg(`mods/tabs/win-${name}.svg`).size(windows && !compact ? 16 : 14);
    const captionSize = compact ? 20 : windows ? 28 : 22;
    return h_flex()
      .id("sheet-tab-row")
      .relative()
      .size_full()
      .min_w(0)
      .pl(left)
      .pr(right)
      .on_size_change(({ width }, cx) => {
        if (width === this.rowWidth) {
          return;
        }
        this.rowWidth = width;
        cx.notify();
      })
      .on_window_mouse_move((e) => {
        if (e.pressed_button !== "left") {
          this.row.pressed = undefined;
        }
      })
      .on_mouse_up("left", () => {
        this.row.pressed = undefined;
      })
      .on_scroll_wheel((e, cx) => {
        viewport.wheel(e);
        viewport.measure(cx);
      })
      .when(Boolean(sidebar?.hidden), (el) =>
        el.child(
          h_flex()
            .h(TAB_HEIGHT)
            .self_end()
            .flex_none()
            .items_center()
            .child(
              Button.new("restore-sidebar")
                .size(28)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(6)
                .text_color(t.muted)
                .hover((s) => s.bg(t.hover).text_color(t.foreground))
                .focus((s) => s.bg(t.selected))
                .accessibility_label("Show sidebar")
                .tooltip("Show sidebar")
                .on_mouse_down("left", stop)
                .on_click(toggleSidebar)
                .child(svg("mods/workspace-chrome/sidebar.svg").size(15)),
            ),
        ),
      )
      .when(hiddenLeft.length > 0, (el) => el.child(more("left", hiddenLeft)))
      .child(
        div()
          .relative()
          .flex_initial()
          .min_w(0)
          .h_full()
          .child(
            h_flex()
              .id("tab-scroll")
              .h_full()
              .items_end()
              .overflow_x_scroll()
              .track_scroll(viewport.scroll)

              .on_size_change((_size, cx) => viewport.resize(cx))
              .children(items),
          )
          .when(hiddenLeft.length > 0, (el) => el.child(fade("left")))
          .when(hiddenRight.length > 0, (el) => el.child(fade("right"))),
      )
      .when(hiddenRight.length > 0, (el) => el.child(more("right", hiddenRight)))
      .child(
        div()
          .h(TAB_HEIGHT)
          .self_end()
          .flex_none()
          .flex()
          .items_center()
          .child(
            button("tab-new", svg("mods/workspace-chrome/plus.svg").size(15), "New tab", () =>
              openOverlay({ mod: "new-menu", kind: "popup", width: 250, height: 512 }),
            ),
          ),
      )
      .child(div().flex_1())
      .child(
        h_flex()
          .h(TAB_HEIGHT)
          .self_end()
          .flex_none()
          .items_center()
          .when(showHeading, (el) =>
            el.child(
              h_flex()
                .w(headingWidth)
                .h(30)
                .flex_none()
                .px(8)
                .items_center()
                .text_size(11.5)
                .font_medium()
                .text_color(t.dim)
                .child("Utilities"),
            ),
          )
          .when(panelIcons, (el) => el.children(controls.map(({ id, title, icon }) => panelButton(id, title, icon))))
          .when(w?.buttons, (el) =>
            el.child(
              h_flex()
                .ml(compact ? 0 : 16)
                .gap(compact ? 4 : 8)
                .flex_none()

                .children(
                  [
                    ["minimize", "min", "Minimize", "window.minimize"],
                    [
                      "maximize",
                      w?.maximized ? "restore" : "max",
                      w?.maximized ? "Restore" : "Maximize",
                      "window.maximize",
                    ],
                    ["close-window", "close", "Close window", "window.close"],
                  ].map(([id, icon, label, command]) =>
                    button(id, windowIcon(icon), label, () => run(command), !windows, captionSize),
                  ),
                ),
            ),
          ),
      );
  }
}
