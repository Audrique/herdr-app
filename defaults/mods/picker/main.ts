import { ListSelection } from "./shared/input/selection.js";
import { liveFamilies } from "./shared/desktop/terminal-tree.js";
import { spaceAvatar } from "./shared/appearance/avatar.js";
import { listMachines } from "./shared/desktop/machines.js";
import { dismiss } from "./shared/desktop/host-options.js";
import type { Context, AsyncContext, Element } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { TabInfo, SpaceInfo, Status, AgentInfo } from "herdr";
import { DialogKeys, dialogLabel, dialogOutline, dialogShortcut } from "./shared/input/dialog-keys.js";
import { View, div, svg } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { agents, spaces, terminals, run, hc, theme, settings } from "herdr";

interface TabRow {
  kind: "ctx";
  w: SpaceInfo;
  ctx: TabInfo;
  mine: Array<AgentInfo>;
  team: number;
}
type Row =
  | TabRow
  | { kind: "head"; w: SpaceInfo }
  | { kind: "earlier"; count: number; expanded: boolean }
  | { kind: "new" }
  | { kind: "space"; machine: string | null };

const rowId = (row: Row) =>
  row.kind === "ctx" ? `tab:${row.ctx.id}` : row.kind === "space" ? `machine:${row.machine ?? ""}` : row.kind;

export default class Picker extends View {
  declare filter: string;
  declare input: InputState;
  declare showMatches: boolean;
  declare keys: DialogKeys;
  declare selection: ListSelection<Row>;
  declare at: number | null;
  declare scroll: number;
  declare showEarlier: boolean;
  declare machines: Array<string>;
  declare listHeight?: number;

  init(_props: unknown, cx: AsyncContext) {
    this.selection = new ListSelection(rowId);
    this.filter = "";
    this.input = InputState.new({ placeholder: "Go to a tab, session or agent…" });
    this.input.on("change", (_e, cx) => {
      this.filter = this.input.value();
      // Reveal matches on every edit without changing the unfiltered fold.
      this.showMatches = true;
      this.selection.resetList();
      this.at = this.filter
        ? Math.max(
            0,
            this.rows()
              .filter((r) => r.kind !== "head")
              .findIndex((r) => r.kind === "ctx"),
          )
        : 0;
      cx.notify();
    });
    this.input.on("submit", (_e, cx) => this.go(cx));
    this.keys = new DialogKeys(cx, "filter", { filter: this.input });
    this.input.focus();
    this.keys.autofocus(cx);
    this.at = null;
    this.scroll = 0;
    this.showEarlier = false;
    this.machines = [];

    cx.spawn(async (cx) => {
      const machines = await listMachines(hc).catch(() => []);
      this.machines = machines.flatMap((m) => (m.state === "connected" && !m.temporary ? [m.name] : []));
      cx.notify();
    });
  }

  close() {
    dismiss();
  }

  rows() {
    const f = this.filter.toLowerCase();
    const all = agents();
    const descendants = liveFamilies(terminals());
    const groups = spaces().map((w) => {
      const ctxs = w.tabs
        .map((ctx) => {
          const mine = all.filter((a) => a.tab === ctx.id);
          return { w, ctx, mine, team: mine.reduce((sum, a) => sum + descendants(a.address).length, 0) };
        })
        .filter(
          (c) =>
            !f || [w.name, c.ctx.name, ...c.mine.map((a) => a.program?.name ?? "")].join(" ").toLowerCase().includes(f),
        );
      return { w, ctxs };
    });
    const busy = groups.filter((p) => p.w.status && p.ctxs.length);
    const quiet = groups.filter((p) => !p.w.status && p.ctxs.length);
    busy.sort((a, b) => Number(b.w.status === "blocked") - Number(a.w.status === "blocked"));
    const out: Array<Row> = [];
    const add = (p: (typeof groups)[number]) => {
      out.push({ kind: "head", w: p.w });
      for (const c of p.ctxs) {
        out.push({ kind: "ctx", ...c });
      }
    };
    busy.forEach(add);
    if (quiet.length) {
      const expanded = f ? this.showMatches : this.showEarlier;
      out.push({ kind: "earlier", count: quiet.length, expanded });
      if (expanded) {
        quiet.forEach(add);
      }
    }
    // A search is for existing work. Enter on a miss must not start a shell.
    if (f) {
      return out;
    }
    out.push({ kind: "new" }, { kind: "space", machine: null });
    for (const m of this.machines) {
      out.push({ kind: "space", machine: m });
    }
    return out;
  }

  selected(clicked?: string) {
    if (this.at === null) {
      return;
    }
    const rows = this.rows().filter((r) => r.kind !== "head");
    return clicked === undefined
      ? this.selection.chosen(rows, this.at)
      : this.selection.pick(rows, this.at, clicked)?.item;
  }

  go(cx: Context, clicked?: string) {
    const r = this.selected(clicked);
    if (!r) {
      return;
    }
    if (r.kind === "earlier") {
      this.at = this.rows()
        .filter((r) => r.kind !== "head")
        .findIndex((r) => r.kind === "earlier");
      if (this.filter) {
        this.showMatches = !this.showMatches;
      } else {
        this.showEarlier = !this.showEarlier;
      }
      if (this.keys.typing) {
        this.input.focus();
      }
      cx.notify();
      return;
    }
    this.close();
    if (r.kind === "ctx") {
      run("tab.select", { id: r.ctx.id });
    } else if (r.kind === "new") {
      run("tab.new");
    } else if (r.kind === "space") {
      run("space.new", { machine: r.machine ?? "" });
    }
  }

  glyph(t: Theme, st: Status | null) {
    if (st === "working") {
      return svg("mods/workspace-chrome/spinner.svg").size(12).flex_none().text_color(t.working).spin(900);
    }
    return div()
      .w(12)
      .flex_none()
      .text_color(st ? (t[st] ?? t.dim) : t.dim)
      .child(st === "idle" ? "○" : st ? "●" : "·");
  }

  render() {
    const t = theme();
    const rows = this.rows();
    const pickable = rows.filter((r) => r.kind !== "head");
    if (this.at === null) {
      this.at = Math.max(
        0,
        pickable.findIndex((r) => r.kind === "ctx" && r.w.active && r.ctx.active),
      );
    }
    this.at = this.selection.reconcile(pickable, this.at);
    const sel = pickable[this.at];
    const H = { head: 29, earlier: 35, new: 36, ctx: 32, space: 32 };
    type Bounds = { top: number; bottom: number };
    const selectable: Array<Bounds> = [];
    let y = 0;
    const bounds = rows.map((r) => {
      const top = y;
      y += H[r.kind];
      const range = { top, bottom: y };
      if (r.kind !== "head") {
        selectable.push(range);
      }
      return range;
    });
    const total = y;
    const height = Math.min(320, this.listHeight ?? 320);
    const fixed = total > height;
    const maxScroll = Math.max(0, total - height);
    this.scroll = Math.max(0, Math.min(this.scroll, maxScroll));
    const selected = selectable[this.at];
    if (selected) {
      this.scroll = Math.max(selected.bottom - height, Math.min(this.scroll, selected.top));
    }
    const place = (el: Element, i: number) =>
      fixed
        ? el
            .absolute()
            .left(0)
            .right(0)
            .top(bounds[i].top - this.scroll)
            .bottom(height - (bounds[i].bottom - this.scroll))
        : el;
    const visible = (i: number) => !fixed || (bounds[i].bottom > this.scroll && bounds[i].top < this.scroll + height);

    const row = (r: Row) => {
      if (r.kind === "head") {
        return h_flex()
          .px(10)
          .pt(10)
          .pb(3)
          .gap(8)
          .items_center()
          .text_size(11)
          .font_semibold()
          .text_color(t.dim)
          .child(div().text_size(12).child(spaceAvatar(r.w.name)))
          .child(r.w.name);
      }
      if (r.kind === "earlier") {
        return h_flex()
          .id("pk-earlier")
          .mt(6)
          .px(10)
          .py(6)
          .border_t(1)
          .border_color(t.border)
          .text_size(12)
          .text_color(t.dim)
          .cursor_pointer()
          .when(r === sel, (el) => el.bg(t.selected).text_color(t.foreground))
          .hover((s) => s.bg(t.hover).text_color(t.foreground))
          .on_click((_e, cx) => this.go(cx, rowId(r)))
          .child(`earlier: ${r.count} quiet session${r.count > 1 ? "s" : ""} ${r.expanded ? "▴" : "▾"}`);
      }
      const on = r === sel;
      if (r.kind === "new" || r.kind === "space") {
        const label = r.kind === "new" ? "new tab" : r.machine ? `new session on ${r.machine}` : "new session";
        return h_flex()
          .id(r.kind === "new" ? "pk-new" : `pk-space-${r.machine ?? "here"}`)
          .mx(4)
          .when(r.kind === "new", (el) => el.mt(4))
          .px(10)
          .h(32)
          .items_center()
          .rounded(7)
          .gap(8)
          .text_color(t.muted)
          .cursor_pointer()
          .when(on, (el) => el.bg(t.selected))
          .hover((s) => s.bg(t.hover))
          .on_click((_e, cx) => this.go(cx, rowId(r)))
          .child(div().w(12).child("+"))
          .child(label);
      }
      const who = r.mine.map((a) => a.program?.name ?? "agent").join(" · ");
      const here = r.w.active && r.ctx.active;
      return h_flex()
        .id(`pk-${r.ctx.id}`)
        .mx(4)
        .px(10)
        .h(32)
        .rounded(7)
        .gap(10)
        .items_center()
        .cursor_pointer()
        .when(on, (el) => el.bg(t.selected))
        .hover((s) => s.bg(t.hover))
        .on_click((_e, cx) => this.go(cx, rowId(r)))
        .child(this.glyph(t, r.ctx.status))
        .child(
          div()
            .flex_1()
            .truncate()
            .text_color(t.foreground)
            .when(here, (d) => d.font_semibold())
            .child(r.ctx.name),
        )
        .when(r.ctx.status === "blocked", (el) =>
          el.child(div().text_size(11).text_color(t.blocked).child("needs you")),
        )
        .when(r.ctx.status === "done", (el) => el.child(div().text_size(11).text_color(t.done).child("finished")))
        .child(
          div()
            .text_size(11)
            .text_color(t.dim)
            .child(who + (r.team ? `  +${r.team}` : "")),
        );
    };

    const body = this.keys
      .popup(v_flex().id("picker"), {
        list: {
          count: pickable.length,
          index: () => this.at ?? -1,
          select: (at: number) => {
            this.at = at;
          },
          wrapArrows: true,
        },
        activate: (_at: number, cx: Context) => this.go(cx),
        cancel: () => this.close(),
        shortcut: (e) => {
          if (!dialogShortcut(e, "close-tab", "ctrl-d")) {
            return false;
          }
          if (e.is_held) {
            return true;
          }
          const target = this.selected();
          if (target?.kind === "ctx") {
            this.close();
            run("tab.close", { id: target.ctx.id });
          }
          return true;
        },
      })
      .w_full()
      .min_h(0)
      .p(18)
      .gap(10)
      .bg(t.popover)
      .text_size(13)
      .child(
        h_flex()
          .items_center()
          .child(div().flex_1().text_size(15).font_semibold().text_color(t.foreground).child("Go to…"))
          .child(
            div()
              .id("picker-esc")
              .px(6)
              .py(2)
              .rounded(5)
              .text_size(11)
              .text_color(t.dim)
              .cursor_pointer()
              .hover((s) => s.bg(t.hover).text_color(t.foreground))
              .on_click(() => this.close())
              .child(dialogLabel("cancel") || "Close"),
          ),
      )
      .child(
        h_flex()
          .h(36)
          .flex_none()
          .px(10)
          .gap(8)
          .items_center()
          .rounded(9)
          .border_1()
          .border_color(t.accent)
          .bg(t.background)
          .child(svg("mods/workspace-chrome/search.svg").size(15).text_color(t.dim))
          .child(Input.new(this.input).flex_1().h_full().text_size(12.8).text_color(t.foreground))
          .when(this.keys.typing || !sel, (el) => dialogOutline(el, this.keys.typing)),
      )
      .child(
        v_flex()
          .id("pk-list")
          .on_size_change((size, cx) => {
            this.listHeight = size.height / settings().zoom;
            cx.notify();
          })
          .h(Math.min(320, total || 36))
          .when(!pickable.length, (el) => el.child(div().id("pk-empty").p(8).text_color(t.muted).child("No matches")))
          .min_h(0)
          .mb(6)
          .when(fixed, (el) =>
            el.overflow_hidden().on_scroll_wheel((e, cx) => {
              this.scroll = Math.max(0, Math.min(this.scroll - e.delta.y, maxScroll));
              // The selection follows the wheel, so the next frame doesn't scroll back to it.
              let at = this.at;
              if (at !== null && selectable[at]) {
                while (at < selectable.length - 1 && selectable[at].top < this.scroll) {
                  at++;
                }
                while (at > 0 && selectable[at].bottom > this.scroll + height) {
                  at--;
                }
                this.at = at;
              }
              cx.notify();
            }),
          )
          .children(
            rows
              .map((r, i) => (visible(i) ? place(row(r), i).when(r === sel && !this.keys.typing, dialogOutline) : null))
              .filter((el) => el !== null),
          ),
      );
    return this.keys.frame(body);
  }
}
