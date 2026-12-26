import { tabLabel, leadPanes } from "./shared/desktop/agent-labels.js";
import { programColors } from "./shared/appearance/program-colors.js";
import { programIcon } from "./shared/appearance/program-icon.js";
import { preferenceMap } from "./shared/json.js";
import { strings } from "./shared/desktop/options.js";
import { blockOptions, textOption, dismiss } from "./shared/desktop/host-options.js";
import type { Context, AsyncContext, Element, ScrollWheelEvent, Task } from "gpui-kit";
import type { Theme, LayoutNode, Click } from "../../frontend.js";
import type { TabInfo, SpaceInfo } from "herdr";
import { View, div, svg, PathBuilder, Background } from "gpui-kit";
import { Button, h_flex, v_flex, ScrollHandle } from "gpui-base";
import {
  spaces,
  panes,
  checking,
  nextCommand,
  run,
  openOverlay,
  theme,
  window,
  shared,
  setShared,
  layout,
  settings,
} from "herdr";
import { fieldOutline, rowHover } from "./shared/input/field-outline.js";
import { selectedRows, VISUAL_ACCENT, VISUAL_BACKGROUND, VISUAL_SECONDARY } from "./shared/input/visual-lines.js";
import { stackActive } from "./shared/desktop/visibility.js";
import { availableUtilities } from "./shared/whistle/utilities.js";
import { DialogKeys, dialogOutline } from "./shared/input/dialog-keys.js";
import { SIDEBAR, findNode, rememberWidth, toggleSidebar } from "./shared/desktop/sidebar.js";

interface Edges {
  left: Array<string>;
  right: Array<string>;
}

const TAB_HEIGHT = 35;
const MENU_ROW_HEIGHT = 31;

function shownPanel(panel: LayoutNode | null, body: LayoutNode | null) {
  return panel && !panel.hidden && body && !body.hidden ? (stackActive(body) ?? null) : null;
}

function savedPanels() {
  const values = preferenceMap(localStorage.getItem("panels"));
  const panels: Record<string, string | null> = {};
  for (const [id, panel] of Object.entries(values)) {
    if (typeof panel === "string" || panel === null) {
      panels[id] = panel;
    }
  }
  return panels;
}

function pick(tab: TabInfo) {
  dismiss();
  run("tab.select", { id: tab.id });
}

function stop(_event: unknown, cx: Context) {
  cx.stop_propagation();
}

function sameIds(a: Array<string>, b: Array<string>) {
  return a.length === b.length && a.every((id, i) => b[i] === id);
}

export default class Tabs extends View {
  declare menu?: { ids: Array<string>; at: number; keys: DialogKeys; scroll: ScrollHandle; selected?: string };
  declare hover: ReturnType<typeof rowHover>;
  declare pressed: string | null;
  declare scroll: ScrollHandle;
  declare swipe: { acc: number; steps: number; at: number; last: number };
  declare shown: Array<TabInfo>;
  declare widths: Map<string, number>;
  declare edges: Edges;
  declare measuring?: Task | null;
  declare pending?: { want: string | null } | null;
  declare utility: string;
  declare iconsVisible: boolean;
  declare space: string;
  declare openUtility?: string | null;
  declare utilities: Array<string>;
  declare selected?: string;
  declare selectedIndex: number;
  declare rowWidth?: number;
  declare shape?: string;

  init(_props: unknown, cx: AsyncContext) {
    // Opened as the popup listing tabs scrolled out of view.
    const { hidden } = blockOptions();
    if (strings(hidden)) {
      this.menu = { ids: hidden, at: 0, keys: new DialogKeys(cx, "tabs"), scroll: ScrollHandle.new() };
      return;
    }
    if (!checking() && textOption("selectionField") === "tabs") {
      this.hover = rowHover("tabs", "nix-whistle.tab-hover");
      cx.spawn(async (cx) => {
        for (;;) {
          this.navigate(await nextCommand(), cx);
        }
      });
    }
    this.pressed = null;
    this.scroll = ScrollHandle.new();
    this.swipe = { acc: 0, steps: 0, at: 0, last: 0 };
    this.shown = [];
    this.widths = new Map();
    this.edges = { left: [], right: [] };
  }

  // scroll_to_item runs after layout. A timer can still see the previous
  // offset, and a scroll without a resize won't trigger a size observer.
  measure(cx: Context, attempt = 0) {
    if (!this.shown.length || this.measuring) {
      return;
    }
    this.measuring = cx.timer.after(30 * 2 ** attempt, (cx) => {
      this.measuring = null;
      // Size observers schedule a fresh measurement when the strip gets space.
      const next = this.hidden();
      const id = this.selected;
      if (
        attempt < 4 &&
        id &&
        (next.left.includes(id) || next.right.includes(id)) &&
        (this.widths.get(id) ?? Infinity) <= this.scroll.viewport_size().width
      ) {
        // Only re-read the position. Never issue another scroll over user input.
        this.measure(cx, attempt + 1);
        return;
      }
      if (!sameIds(next.left, this.edges.left) || !sameIds(next.right, this.edges.right)) {
        this.edges = next;
        cx.notify();
      }
    });
  }

  // Tabs at least partly scrolled out of view on each side, nearest first.
  hidden() {
    const off = this.scroll.offset().x,
      view = this.scroll.viewport_size().width;
    const left: Array<string> = [],
      right: Array<string> = [];
    if (view <= 0) {
      return { left, right };
    }
    let x = 0;
    for (const { id } of this.shown) {
      const w = this.widths.get(id);
      if (w === undefined) {
        return this.edges;
      }
      if (x < off - 1) {
        left.unshift(id);
      } else if (x + w > off + view + 1) {
        right.push(id);
      }
      x += w;
    }
    return { left, right };
  }

  savePanel(space: string, value: string | null) {
    const panels = savedPanels();
    if (checking() || panels[space] === value) {
      return;
    }
    localStorage.setItem("panels", JSON.stringify({ ...panels, [space]: value }));
  }

  showPanel(value: string | null, cx: Context) {
    const pending = { want: value };
    this.pending = pending;
    // The commands and a reset can both land before the next paint.
    cx.timer.after(1000, (cx) => {
      if (this.pending !== pending) {
        return;
      }
      this.pending = null;
      cx.notify();
    });
    if (value) {
      run("layout.select", { stack: "panel-body", child: value });
      run("layout.show", { id: "panel" });
    } else {
      run("layout.hide", { id: "panel" });
    }
  }

  choosePanel(space: SpaceInfo | undefined, value: string | null, cx: Context) {
    if (space) {
      this.savePanel(space.id, value);
    }
    this.showPanel(value, cx);
  }

  selectUtility(id: string) {
    this.utility = id;
    if (textOption("selectionField") !== "tabs" || checking()) {
      return;
    }
    const selected = this.iconsVisible ? id : null;
    if (shared("nix-whistle.selected-utility") !== selected) {
      setShared("nix-whistle.selected-utility", selected);
    }
  }

  // Both toggle and close must still belong to the session and stack we drew.
  panelContext(owner?: string) {
    const space = spaces().find((s) => s.active);
    if (owner !== undefined && owner !== encodeURIComponent(space?.id ?? "")) {
      return;
    }
    if (space && this.space && space.id !== this.space) {
      return;
    }
    const root = layout(),
      body = findNode(root, "panel-body");
    if (this.openUtility !== shownPanel(findNode(root, "panel"), body)) {
      return;
    }
    return { space, body };
  }

  activateUtility(id: string, cx: Context, owner?: string) {
    const context = this.panelContext(owner);
    if (!context) {
      return;
    }
    const { space, body } = context;
    // Recheck the panel stack in case it changed after the last paint.
    const controls = availableUtilities(window()?.platform, body);
    if (!this.utilities.includes(id) || !controls.some((tool) => tool.id === id)) {
      return;
    }
    this.selectUtility(id);
    cx.notify();
    const opening = this.openUtility !== id;
    this.choosePanel(space, opening ? id : null, cx);
    // Only explicit activation takes selection from the terminal.
    const state = shared("whistle");
    if (
      state?.sticky &&
      state.mode === "whistle" &&
      textOption("selectionField") === "tabs" &&
      body?.children?.some((child) => child.id === id && child.content?.props?.selectionField === id)
    ) {
      run(opening ? "nix-whistle.field:panel" : "nix-whistle.field:main");
    }
  }

  navigate(command: string, cx: Context) {
    if (command.startsWith("close-utility:")) {
      const [, id, owner] = command.split(":");
      // Close must work even when its icon has been disabled or hidden.
      if (!id || id !== this.openUtility || owner === undefined) {
        return;
      }
      const context = this.panelContext(owner);
      if (!context) {
        return;
      }
      this.choosePanel(context.space, null, cx);
      if (shared("whistle")?.mode === "whistle") {
        run("nix-whistle.field:main");
      }
      return;
    }
    if (!this.utilities?.length) {
      return;
    }
    if (command.startsWith("utility-")) {
      const [id, owner] = command.slice(8).split(":");
      return this.activateUtility(id, cx, owner);
    }
    if (shared("keynav")?.active !== "utilities") {
      return;
    }
    if (command.startsWith("keynav-pick:") || command.startsWith("keynav-close:")) {
      // Motion may arrive before the strip publishes its new selection.
      // Recheck the icon on delivery and never turn a stale close into an open.
      const [action, id, owner] = command.split(":");
      if (action === "keynav-close" && id !== this.openUtility) {
        return;
      }
      if (owner !== undefined && this.iconsVisible && id === this.utility) {
        this.activateUtility(id, cx, owner);
      }
      return;
    }
    if (command === "keynav-pick") {
      return this.activateUtility(this.utility, cx);
    }
    const delta = command === "keynav-left" ? -1 : command === "keynav-right" ? 1 : 0;
    const index = this.utilities.indexOf(this.utility);
    if (delta < 0 && index === 0) {
      return run("nix-whistle.utilities-left");
    }
    const next =
      command === "keynav-current"
        ? this.openUtility
        : command === "keynav-enter-from-tabs" || command === "keynav-first"
          ? this.utilities[0]
          : command === "keynav-last"
            ? this.utilities.at(-1)
            : delta
              ? this.utilities[index + delta]
              : null;
    if (next && this.utilities.includes(next)) {
      this.selectUtility(next);
      cx.notify();
    }
  }

  // One tab per wheel notch. A touchpad or smooth-scrolling mouse sends many
  // small events per gesture: a short swipe or one smoothed notch (about
  // 25 px) switches one tab, a longer swipe keeps going a tab per 60 px, at
  // most one every 100 ms so each shows.
  wheel(e: ScrollWheelEvent) {
    if (e.delta_lines) {
      if (e.delta_lines.y) {
        run(e.delta_lines.y > 0 ? "tab.prev" : "tab.next");
      }
      return;
    }
    const s = this.swipe,
      now = Date.now();
    // Phases often arrive only as moves (a macOS touchpad included): a pause
    // or a turn starts a new gesture.
    if (e.touch_phase === "started" || now - s.at > 250 || e.delta.y * s.acc < 0) {
      Object.assign(s, { acc: 0, steps: 0 });
    }
    s.at = now;
    s.acc += e.delta.y;
    const need = s.steps ? 60 : 20;
    if (Math.abs(s.acc) < need || now - s.last < 100) {
      return;
    }
    s.acc -= Math.sign(s.acc) * need;
    s.steps++;
    s.last = now;
    run(e.delta.y > 0 ? "tab.prev" : "tab.next");
  }

  // The first space follows the saved layout clicks. Only a space switch
  // restores a panel from the tab row's own store.
  syncPanel(
    space: Pick<SpaceInfo, "id"> | undefined,
    panel: LayoutNode | null,
    body: LayoutNode | null,
    enabled: Array<string>,
    cx: Context,
  ) {
    if (!space || !panel) {
      return;
    }
    const now = shownPanel(panel, body);
    const stored = savedPanels()[space.id];
    if (space.id !== this.space) {
      const switching = this.space !== undefined;
      this.space = space.id;
      this.pending = null;
      const want = typeof stored === "string" && enabled.includes(stored) ? stored : null;
      if (switching && want !== now) {
        this.showPanel(want, cx);
        return;
      }
    }
    if (this.pending && this.pending.want !== now) {
      return;
    }
    this.pending = null;
    // Preserve an unavailable personal panel choice across upgrades.
    if (now !== null || typeof stored !== "string" || enabled.includes(stored)) {
      this.savePanel(space.id, now);
    }
  }

  renderMenu(t: Theme, menu: NonNullable<Tabs["menu"]>) {
    const tabs = (spaces().find((s) => s.active)?.tabs ?? []).filter((tab) => menu.ids.includes(tab.id));
    // An empty popup would still own the keyboard, even without any rows.
    if (!tabs.length) {
      dismiss();
      return div();
    }
    const allPanes = panes();
    const leads = leadPanes(allPanes);
    // A terminal can exit while the menu is open. Keep the same tab, or
    // the nearest remaining row if the selected tab itself disappeared.
    const retained = tabs.findIndex((tab) => tab.id === menu.selected);
    const next = retained >= 0 ? retained : Math.min(menu.at, tabs.length - 1);
    if (next !== menu.at) {
      menu.scroll.scroll_to_item(next);
    }
    menu.at = next;
    menu.selected = tabs[menu.at].id;
    const root = menu.keys
      .popup(v_flex().id("hidden-tabs"), {
        list: {
          count: tabs.length,
          index: () => menu.at,
          wrapArrows: true,
          select: (at: number) => {
            menu.at = at;
            menu.selected = tabs[at].id;
            menu.scroll.scroll_to_item(at);
          },
        },
        activate: (at: number) => pick(tabs[at]),
        cancel: dismiss,
      })
      .w_full()
      .min_h(0)
      .p(5)
      .bg(t.popover)
      .text_size(12.8)
      .child(
        h_flex()
          .h(28)
          .flex_none()
          .px(8)
          .items_center()
          .justify_between()
          .text_size(11)
          .text_color(t.dim)
          .child("More tabs"),
      );
    // Keep the tab indices relative to the scrollable list.
    const list = v_flex()
      .id("hidden-tab-list")
      .min_h(0)
      .h(Math.min(tabs.length, 9) * MENU_ROW_HEIGHT)
      .overflow_y_scrollbar()
      .mode("hover")
      .track_scroll(menu.scroll)
      .children(
        tabs.map((tab, i) => {
          const lead = leads.get(tab.id);
          const pic = programIcon(lead?.program, 14, t.muted);
          return h_flex()
            .id(`hidden-tab-${tab.id}`)
            .h(MENU_ROW_HEIGHT)
            .px(8)
            .gap(9)
            .rounded(7)
            .items_center()
            .flex_none()
            .text_color(t.foreground)
            .when(i === menu.at, (el) => dialogOutline(el.bg(t.selected)))
            .hover((s) => s.bg(t.hover))
            .cursor_pointer()
            .on_click(() => pick(tab))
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
        }),
      );
    return menu.keys.frame(root.child(list), {
      label: [
        ["vertical", "Move"],
        ["pick", "Select"],
      ],
    });
  }

  render(cx: Context) {
    const t = theme();
    if (this.menu) {
      return this.renderMenu(t, this.menu);
    }
    const space = spaces().find((p) => p.active);
    const shown = space?.tabs ?? [];
    const selection = textOption("selectionField") === "tabs" ? shared("whistle")?.visual : undefined;
    const visual = selection?.kind === "tab" && selection.focused === space?.id ? selection : undefined;
    const marked = visual && new Set(selectedRows(visual));
    const selected = visual?.rows[visual.cursor] ?? shown.find((tab) => tab.active)?.id;
    const active = shown.findIndex((tab) => tab.id === selected);
    this.hover?.retain((id) => shown.some((c) => c.id === id && !c.settled));
    const outline = fieldOutline(textOption("selectionField"), selected, visual && VISUAL_ACCENT);
    const allPanes = panes();
    const leads = leadPanes(allPanes);
    const root = layout(),
      sidebar = findNode(root, SIDEBAR.id),
      w = window();
    rememberWidth(sidebar);
    // With the sidebar gone the sheet would touch the window's edge: give it the same margin as on the right.
    const leftMargin = findNode(root, "sheet-left-margin");
    if (leftMargin && Boolean(leftMargin.hidden) === Boolean(sidebar?.hidden)) {
      run(sidebar?.hidden ? "layout.show" : "layout.hide", { id: "sheet-left-margin" });
    }
    // Old saved rails and a dragged-narrow sidebar can be smaller than the window buttons.
    const lightsPadding =
      w?.platform === "macos" && w.titlebar === "none" && !w.fullscreen && root?.traffic_lights
        ? Math.max(
            0,
            (root.traffic_lights[0] + 64) / settings().zoom - (sidebar?.hidden ? 0 : (sidebar?.size?.px ?? 0)),
          )
        : 0;
    if (selected !== this.selected || active !== this.selectedIndex) {
      this.selected = selected;
      this.selectedIndex = active;
      if (active >= 0) {
        this.scroll.scroll_to_item(active);
      }
    }
    const panel = findNode(root, "panel"),
      body = findNode(root, "panel-body");
    const controls = availableUtilities(w?.platform, body);
    const enabled = controls.map(({ id }) => id);
    const windows = w?.platform === "windows";
    const rowWidth = (this.rowWidth ?? Infinity) / settings().zoom;
    const captions = w?.buttons ? 3 * (windows ? 28 : 22) + 2 * 8 + 16 : 0;
    const restore = sidebar?.hidden ? 28 : 0;
    const compact = rowWidth - Math.max(11, lightsPadding) - 12 - captions - restore - 28 < 90;
    const left = Math.max(compact ? 4 : 11, lightsPadding);
    const right = compact ? 4 : 12;
    const captionWidth = w?.buttons && compact ? 3 * 20 + 2 * 4 : captions;
    const tabRoom = rowWidth - left - right - restore - captionWidth - 28;
    // Keep room for the active tab before giving any of it to the panels.
    const panelWidths = controls.reduce((width, control) => width + control.width, 0);
    const headingWidth = 64;
    const panelRoom = tabRoom - 110;
    // Use square buttons before hiding the strip. Keep the active tab's
    // space even when all utilities are enabled.
    const iconWidth = Math.max(18, Math.min(32, Math.floor(panelRoom / Math.max(1, controls.length))));
    const iconWidths = controls.length * iconWidth;
    const panelIcons = panelRoom >= iconWidths;
    const showHeading = controls.length > 0 && panelRoom >= iconWidths + headingWidth;
    const panelLabels = panelRoom >= panelWidths + headingWidth;
    const tabWidth =
      tabRoom - (showHeading ? headingWidth : 0) - (panelLabels ? panelWidths : panelIcons ? iconWidths : 0);
    const narrowTab = tabWidth < 145;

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
    const item = (c: TabInfo, i: number) => {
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
        .when(!!this.hover, (el) => this.hover.track(el, c.id))
        .text_color(ink)
        .on_mouse_down("left", (e, cx) => {
          cx.stop_propagation();
          this.pressed = c.id;
          if (e.click_count === 2) {
            run("tab.rename", { id: c.id });
          }
        })
        .on_mouse_up("left", () => {
          const from = this.pressed;
          this.pressed = null;
          if (from && from !== c.id && shown.some((tab) => tab.id === from)) {
            run("tab.move", { id: from, index: i + 1 });
          } else {
            run("tab.select", { id: c.id });
          }
        })
        .on_mouse_down("right", (_e, cx) => {
          cx.stop_propagation();
          if (!space) {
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
                run("tab.close", { id: c.id });
              })
              .child(svg("mods/pane/close.svg").size(12)),
          ),
        );
      return (
        h_flex()
          .id(`tab-slot-${c.id}`)
          .relative()
          .h(TAB_HEIGHT)
          .items_start()
          .flex_none()
          .when(c.active && !compact, (el) => el.px(9))
          // A rename or status dot on this or an earlier tab can push the active one out.
          .on_size_change((size, cx) => {
            this.widths.set(c.id, size.width / settings().zoom);
            if (i <= active) {
              this.scroll.scroll_to_item(active);
              cx.notify();
            }
            this.measure(cx);
          })
          .child(outline(tab, c.id, 9, marked?.has(c.id) ? VISUAL_SECONDARY : undefined))
          .when(c.active && !compact, (el) => el.child(foot("left").left(0)))
          .when(c.active && !compact, (el) => el.child(foot("right").right(0)))
      );
    };
    this.shown = shown;
    const ids = new Set(shown.map((tab) => tab.id));
    for (const id of this.widths.keys()) {
      if (!ids.has(id)) {
        this.widths.delete(id);
      }
    }
    if (!shown.length) {
      this.measuring?.cancel();
      this.measuring = null;
      this.edges = { left: [], right: [] };
    }
    const shape = `${[...ids]}|${selected}|${this.rowWidth}`;
    if (shape !== this.shape) {
      this.shape = shape;
      this.measuring?.cancel();
      this.measuring = null;
      this.measure(cx);
    }
    const hiddenLeft = this.edges.left.filter((id) => ids.has(id)),
      hiddenRight = this.edges.right.filter((id) => ids.has(id));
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
    this.syncPanel(space, panel, body, enabled, cx);
    this.utilities = enabled;
    this.openUtility = shownPanel(panel, body);
    this.iconsVisible = panelIcons && controls.length > 0;
    this.selectUtility(enabled.includes(this.utility) ? this.utility : enabled[0]);
    if (
      textOption("selectionField") === "tabs" &&
      !checking() &&
      Boolean(shared("keynav.field:utilities")) !== this.iconsVisible
    ) {
      setShared("keynav.field:utilities", this.iconsVisible ? { v: 3, label: "Utilities" } : null);
    }
    const highlight = fieldOutline("utilities", this.utility);
    const shortcuts = shared("whistle")?.utilityShortcuts;
    const panelButton = (id: string, label: string, icon: string) => {
      const on = this.openUtility === id;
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
          .on_click((_e, cx) => this.activateUtility(id, cx, encodeURIComponent(space?.id ?? "")))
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
          this.pressed = null;
        }
      })
      .on_mouse_up("left", () => {
        this.pressed = null;
      })
      .on_scroll_wheel((e, cx) => {
        this.wheel(e);
        this.measure(cx);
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
              .track_scroll(this.scroll)
              .on_size_change((_size, cx) => {
                if (active >= 0) {
                  this.scroll.scroll_to_item(active);
                  cx.notify();
                }
                this.measure(cx);
              })
              .children(shown.map(item)),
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
                .child(
                  button(
                    "minimize",
                    windowIcon("min"),
                    "Minimize",
                    () => run("window.minimize"),
                    !windows,
                    captionSize,
                  ),
                )
                .child(
                  button(
                    "maximize",
                    windowIcon(w?.maximized ? "restore" : "max"),
                    w?.maximized ? "Restore" : "Maximize",
                    () => run("window.maximize"),
                    !windows,
                    captionSize,
                  ),
                )
                .child(
                  button(
                    "close-window",
                    windowIcon("close"),
                    "Close window",
                    () => run("window.close"),
                    !windows,
                    captionSize,
                  ),
                ),
            ),
          ),
      );
  }
}
