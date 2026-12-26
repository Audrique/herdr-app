import { programIcon } from "./shared/appearance/program-icon.js";
import { programColors } from "./shared/appearance/program-colors.js";
import { textOption } from "./shared/desktop/host-options.js";
import type { Theme } from "../../frontend.js";
import { View, div, svg } from "gpui-kit";
import { h_flex } from "gpui-base";
import { panes, run, theme, home, shared } from "herdr";
import { selectedRows, VISUAL_BACKGROUND } from "./shared/input/visual-lines.js";

function folder(cwd: string | null) {
  if (!cwd) {
    return "";
  }
  const h = home();
  return cwd === h ? "~" : cwd.startsWith(h + "/") ? "~" + cwd.slice(h.length) : cwd;
}

function programInk(theme: Theme, background: string): Theme {
  const colors = programColors(background);
  if (!colors) {
    return theme;
  }
  const { foreground, dim, hover } = colors;
  return {
    ...theme,
    foreground,
    muted: foreground,
    dim,
    hover,
    accent: foreground,
    working: foreground,
    blocked: foreground,
    done: foreground,
  };
}

export default class Pane extends View {
  declare hovered: boolean;

  init() {
    this.hovered = false;
  }

  button(t: Theme, id: string, icon: string, command: string, args: { pane?: string; direction?: "right" | "down" }) {
    return div()
      .id(id)
      .p(3)
      .rounded(4)
      .text_color(t.dim)
      .hover((s) => s.bg(t.hover).text_color(t.foreground))
      .on_click((_e, cx) => {
        cx.stop_propagation();
        run(command, args);
      })
      .child(svg(`mods/pane/${icon}.svg`).size(14));
  }

  render() {
    const pane = textOption("pane");
    const all = panes();
    const p = all.find((p) => p.pane === pane);
    if (!p) {
      return div();
    }
    const base = theme();
    const selection = shared("whistle")?.visual;
    const visual = selection?.kind === "pane" && selection.tab === p.tab ? selection : undefined;
    const marked = visual && selectedRows(visual).includes(p.pane);
    const background = marked ? VISUAL_BACKGROUND : p.program_background;
    const t = background ? programInk(base, background) : base;
    // A program that sets no title leaves the terminal's address ("t16"): that isn't a name.
    const title = p.title && p.title !== p.terminal && !/^t\d+$/.test(p.title) ? p.title : null;
    const name =
      p.name || ((p.program?.agent || p.program?.shell) && p.program.name) || title || p.program?.name || "terminal";
    const pic = programIcon(p.program, 14, p.focused ? t.foreground : t.dim);
    const st = p.status;
    return h_flex()
      .id(`pane-head-${pane}`)
      .size_full()
      .px(14)
      .gap(8)
      .items_center()
      .when(!background, (el) => el.bg(t.background))
      .when(!!marked, (el) => el.bg(VISUAL_BACKGROUND))
      .text_size(12.5)
      .on_hover((hovered, cx) => {
        this.hovered = hovered;
        cx.notify();
      })
      .on_click(() => run("pane.focus", { pane }))
      .children(
        pic
          ? [
              div()
                .flex_none()
                .opacity(p.focused || background ? 1 : 0.6)
                .child(pic),
            ]
          : [],
      )
      .child(
        div()
          .flex_none()
          .truncate()
          .max_w(260)
          .font_medium()
          .text_color(p.focused ? t.foreground : t.muted)
          .child(name),
      )
      .when(p.zoomed, (el) =>
        el.child(
          h_flex()
            .id(`ph-zoomed-${pane}`)
            .flex_none()
            .h(20)
            .px(7)
            .gap(5)
            .items_center()
            .rounded(6)
            .bg(`${t.accent}24`)
            .text_size(11)
            .font_medium()
            .text_color(t.accent)
            .cursor_pointer()
            .hover((s) => s.bg(`${t.accent}38`))
            .tooltip("Show all panes")
            .on_click((_e, cx) => {
              cx.stop_propagation();
              run("pane.zoom", { pane });
            })
            .child(svg("mods/pane/unzoom.svg").size(12))
            .child(`Zoomed · ${all.filter((o) => o.tab === p.tab).length} panes`),
        ),
      )
      .child(
        div()
          .flex_1()
          .truncate()
          .text_color(t.dim)
          .child(p.branch ? `${folder(p.cwd)} · ${p.branch}` : folder(p.cwd)),
      )
      .when(st === "working", (el) =>
        el.child(svg("mods/workspace-chrome/spinner.svg").size(12).flex_none().text_color(t.working).spin(900)),
      )
      .when(st === "blocked", (el) =>
        el.child(
          div()
            .flex_none()
            .px(6)
            .h(18)
            .flex()
            .items_center()
            .rounded(5)
            .bg(`${t.blocked}26`)
            .text_size(10.5)
            .font_semibold()
            .text_color(t.blocked)
            .child("Needs you"),
        ),
      )
      .when(st === "done", (el) => el.child(div().size(7).flex_none().rounded(4).bg(t.done)))
      .when(this.hovered, (el) =>
        el
          .child(this.button(t, `ph-r-${pane}`, "split-right", "pane.split", { direction: "right", pane }))
          .child(this.button(t, `ph-d-${pane}`, "split-down", "pane.split", { direction: "down", pane }))
          .child(this.button(t, `ph-z-${pane}`, p.zoomed ? "unzoom" : "zoom", "pane.zoom", { pane }))
          .child(this.button(t, `ph-x-${pane}`, "close", "pane.close", { pane })),
      );
  }
}
