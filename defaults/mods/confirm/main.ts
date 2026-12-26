// Asks before something destructive, e.g. "Close space?". Opened as a
// dialog with props { title, detail, command: { name, args } }.
// Enter confirms (runs the command), Esc cancels.

import type { AsyncContext, Color } from "gpui-kit";
import type { Click, WhistleState } from "../../frontend.js";
import { DialogKeys, dialogHints, dialogOutline } from "./dialog-keys.js";
import { selectedRows, VISUAL_ACCENT, VISUAL_BACKGROUND } from "./visual-lines.js";
import { View, div } from "gpui-kit";
import { v_flex, h_flex, ScrollHandle } from "gpui-base";
import { run, props, closeOverlay, theme, spaces, panes, machines, terminals, notify } from "herdr";

type Selection = NonNullable<WhistleState["visual"]>;
type Review = {
  commands: Array<{ name: string; args: Record<string, unknown> }>;
  rows: Array<{ id: string; name: string; machine?: string | null; tabs?: number; panes?: number; terminals: number }>;
  total: number;
  closesSession?: boolean;
  closesTab?: boolean;
};

// Match kill_tree(include_placed=true). A child selected alongside a parent
// belongs to that parent's native review scope, never a second kill request.
function reviewAgents(ids: Array<string>, skipped: Array<string> = []): Review | undefined {
  const live = new Map(
    terminals()
      .filter((t) => t.state === "live")
      .map((t) => [t.address, t]),
  );
  const children = new Map<string, Array<string>>();
  for (const t of live.values()) {
    if (!t.parent) {
      continue;
    }
    if (!children.has(t.parent)) {
      children.set(t.parent, []);
    }
    children.get(t.parent)!.push(t.address);
  }
  const selected = new Set(ids);
  const review: Review = { commands: [], rows: [], total: 0 };
  for (const id of ids) {
    const terminal = live.get(id);
    if (!terminal) {
      return;
    }
    const ancestors = new Set<string>();
    let parent = terminal.parent;
    while (parent && live.has(parent)) {
      if (ancestors.has(parent)) {
        return;
      }
      ancestors.add(parent);
      parent = live.get(parent)!.parent;
    }
    if ([...ancestors].some((a) => selected.has(a))) {
      continue;
    }
    const tree = [id];
    for (const address of tree) {
      tree.push(...(children.get(address) ?? []));
    }
    if (tree.some((address) => skipped.includes(address))) {
      return;
    }
    review.commands.push({
      name: "terminal.kill",
      args: { terminal: id, include_placed: true, confirmed: [id, true, tree.sort()] },
    });
    review.rows.push({
      id,
      name: terminal.labels?.["herdr.agent_name"] || terminal.name || terminal.program?.name || id,
      terminals: tree.length,
    });
    review.total += tree.length;
  }
  return review;
}

// Match AppWindow::ask_close. Keep native scope checks and Recently Closed.
function reviewSelection(selection: Selection): Review | undefined {
  const ids = selectedRows(selection);
  if (!ids.length || new Set(ids).size !== ids.length) {
    return;
  }
  if (selection.kind === "agent") {
    return reviewAgents(ids, selection.skipped);
  }
  const tabRange = selection.kind === "tab";
  const live = new Map(spaces().map((s) => [s.id, s]));
  const ready = new Set(
    machines()
      .filter((m) => m.layout === "ready")
      .map((m) => m.name),
  );
  const all = panes();
  const commands: Review["commands"] = [];
  const rows: Review["rows"] = [];
  let total = 0;
  if (selection.kind === "pane") {
    if (!selection.focused) {
      return;
    }
    const space = live.get(selection.focused);
    const tab = space?.tabs.find((t) => t.id === selection.tab && t.active && !t.settled);
    if (!space?.active || !ready.has(space.machine) || !tab) {
      return;
    }
    const members = all.filter((p) => p.tab === tab.id);
    const visible = members.filter((p) => !tab.zoomed || p.zoomed);
    if (
      members.length !== tab.panes ||
      visible.length !== selection.rows.length ||
      visible.some((p, i) => p.pane !== selection.rows[i])
    ) {
      return;
    }
    for (const p of visible) {
      if (!ids.includes(p.pane)) {
        continue;
      }
      const name = p.name ?? p.terminal ?? "mod pane";
      const terminals = p.terminal === null ? 0 : 1;
      const detail = `${space.name} · tab ${tab.name} · ${name}\nPanes: 1 · Terminals to end: ${terminals}`;
      const confirmed = ["pane.close", p.pane, space.id, detail, [[tab.id, p.pane, p.terminal]]];
      commands.push({ name: "pane.close", args: { pane: p.pane, confirmed } });
      rows.push({ id: p.pane, name, machine: space.machine, terminals });
      total += terminals;
    }
    if (ids.length === tab.panes) {
      const whole = reviewSelection({ kind: "tab", focused: space.id, rows: [tab.id], anchor: 0, cursor: 0 });
      return whole && { ...whole, rows, closesTab: true };
    }
    // The first terminal can supply the session name in every native scope.
    return { commands: commands.reverse(), rows, total };
  }
  for (const id of ids) {
    const space = live.get(tabRange ? selection.focused! : id);
    if (!space || !ready.has(space.machine)) {
      return;
    }
    const tab = tabRange ? space.tabs.find((t) => t.id === id && !t.settled) : undefined;
    if (tabRange && (!tab || !space.active)) {
      return;
    }
    const scope = tab ? [tab] : space.tabs;
    const tabs = new Set(scope.map((t) => t.id));
    const affected = all.filter((p) => tabs.has(p.tab)).map((p) => [p.tab, p.pane, p.terminal]);
    if (!tabs.size || affected.length !== scope.reduce((n, t) => n + t.panes, 0)) {
      return;
    }
    const terminals = affected.filter(([, , address]) => address !== null).length;
    const label = tab ? `tab ${tab.name}` : `tabs: ${tabs.size}`;
    const detail = `${space.name} · ${label}\nPanes: ${affected.length} · Terminals to end: ${terminals}`;
    const name = tab ? "tab.close" : "space.close";
    commands.push({ name, args: { id, confirmed: [name, id, space.id, detail, affected] } });
    rows.push({
      id,
      name: tab?.name ?? space.name,
      machine: space.machine,
      tabs: tabs.size,
      panes: affected.length,
      terminals,
    });
    total += terminals;
  }
  if (tabRange) {
    const space = live.get(selection.focused!)!;
    if (space.tabs.length === ids.length) {
      // Closing the last tab is a session close. Review that exact scope once.
      const whole = reviewSelection({ kind: "session", rows: [space.id], anchor: 0, cursor: 0 });
      return whole && { ...whole, rows, closesSession: true };
    }
    // Unnamed tabs use their one-based position in the native scope.
    const order = space.tabs.filter((t) => ids.includes(t.id)).map((t) => t.id);
    if (order.some((id, i) => ids[i] !== id)) {
      return;
    }
    commands.reverse();
  }
  return { commands, rows, total };
}

const changed = "Selection changed or unavailable. Select again.";

export default class Confirm extends View {
  declare keys: DialogKeys;
  declare selection?: Selection;
  declare review?: Review;
  noun = "session";
  count = 0;
  declare scroll?: ScrollHandle;
  at = 0;
  declare submitted?: boolean;

  init(_props: unknown, cx: AsyncContext) {
    const selection = props()?.sessions ?? props()?.selection;
    if (selection) {
      this.selection = selection;
      this.count = selectedRows(selection).length;
      this.noun = selection.kind ?? "session";
      this.review = reviewSelection(selection);
      if (this.review) {
        this.scroll = ScrollHandle.new();
      }
    }
    this.keys = new DialogKeys(cx, selection && !this.review ? "no" : "yes");
  }

  yes() {
    if (this.submitted) {
      return;
    }
    this.submitted = true;
    const p = props();
    closeOverlay(p.overlay);
    if (this.selection) {
      // Check the whole batch before sending even the first close.
      if (!this.review || JSON.stringify(this.review) !== JSON.stringify(reviewSelection(this.selection))) {
        return notify({ title: `No ${this.noun}s closed`, body: changed, level: "warning" });
      }
      for (const { name, args } of this.review.commands) {
        run(name, args);
      }
      return;
    }
    run(p.command.name, p.command.args ?? {});
  }

  sessionTable(review: NonNullable<typeof this.review>) {
    const t = theme();
    const { rows, total } = review;
    const column = (value: string | number, width: number) =>
      div().w(width).flex_none().text_center().child(String(value));
    const name = (label: string) => div().flex_1().min_w(0).truncate().child(label);
    const row = () => h_flex().h(26).px(8).items_center().flex_none();
    const active = rows[this.at];
    const showPanes = this.noun === "session" || this.noun === "tab";
    const heading = { agent: "Agent tree", tab: "Tab", pane: "Pane" }[this.noun] ?? "Session";
    return v_flex()
      .flex_1()
      .min_h(0)
      .text_size(12)
      .text_color(t.foreground)
      .child(
        div()
          .flex_none()
          .child(
            `${total} terminal${total === 1 ? "" : "s"} will end. ` +
              (this.noun === "agent"
                ? "Includes descendants in other panes and tabs."
                : review.closesTab
                  ? `Closing all panes closes this ${review.closesSession ? "session" : "tab"}.`
                  : review.closesSession
                    ? "Closing all tabs closes this session."
                    : "Saved Spaces and files stay in place."),
          ),
      )
      .child(
        row()
          .text_color(t.muted)
          .child(name(heading))
          .when(this.noun === "session", (el) => el.child(column("Tabs", 45)))
          .when(showPanes, (el) => el.child(column("Panes", 50)))
          .child(column("Terminals", 74)),
      )
      .child(
        v_flex()
          .id("session-review")
          .flex_1()
          .min_h(0)
          .overflow_y_scrollbar()
          .mode("hover")
          .track_scroll(this.scroll!)
          .children(
            rows.map((item, index) =>
              row()
                .id(`review-${item.id}`)
                .rounded(5)
                .when(index === this.at, (el) => el.bg(VISUAL_BACKGROUND))
                .tooltip(`${item.name} · ${item.id}`)
                .child(name(JSON.stringify(item.name).slice(1, -1)))
                .when(this.noun === "session", (el) => el.child(column(item.tabs!, 45)))
                .when(showPanes, (el) => el.child(column(item.panes!, 50)))
                .child(column(item.terminals, 74)),
            ),
          ),
      )
      .child(
        h_flex()
          .flex_none()
          .gap(8)
          .pt(4)
          .text_size(11)
          .text_color(t.muted)
          .child(
            div()
              .text_color(VISUAL_ACCENT)
              .child(`${this.at + 1} / ${rows.length}`),
          )
          .child(name(this.noun === "agent" ? active.id : `${active.machine || "This computer"} · ${active.id}`)),
      );
  }

  render() {
    const t = theme();
    const p = props() ?? {};
    const cancel = () => closeOverlay(p.overlay);
    const canConfirm = !this.selection || !!this.review;
    const noun = `${this.noun}${this.count === 1 ? "" : "s"}`;
    const button = (id: string, label: string, bg: Color, fg: Color, onClick: Click) =>
      h_flex()
        .id(id)
        .h(32)
        .px(14)
        .items_center()
        .rounded(8)
        .border_1()
        .border_color(id === "no" ? t.input : bg)
        .bg(bg)
        .text_color(fg)
        .when(this.keys.field === id, (el) => dialogOutline(el.bg(t.selected).text_color(t.foreground)))
        .cursor_pointer()
        .hover((s) => s.opacity(0.88))
        .on_click(onClick)
        .child(label);
    const body = this.keys
      .popup(v_flex().id("confirm"), {
        rows: [canConfirm ? ["no", "yes"] : ["no"]],
        scroll: this.review
          ? (key, cx) => {
              const delta = { up: -1, down: 1, pageup: -5, pagedown: 5 }[key];
              this.at = Math.max(0, Math.min(this.review!.rows.length - 1, this.at + delta));
              this.scroll!.scroll_to_item(this.at);
              cx.notify();
            }
          : undefined,
        activate: (field) => (field === "yes" ? this.yes() : cancel()),
        cancel,
      })
      .size_full()
      .min_h(0)
      .p(18)
      .gap(12)
      .rounded(8)
      .bg(t.popover)
      .text_size(13)
      .child(
        h_flex()
          .items_center()
          .child(
            div()
              .flex_1()
              .text_size(15)
              .font_semibold()
              .text_color(t.foreground)
              .child(this.selection ? `Close ${this.count} ${noun}?` : (p.title ?? "Are you sure?")),
          ),
      )
      .child(
        this.review
          ? this.sessionTable(this.review)
          : div()
              .flex_1()
              .min_h(0)
              .overflow_y_scrollbar()
              .text_color(t.muted)
              .child(
                this.selection
                  ? changed + (this.noun === "agent" ? " To skip a helper, also skip its parent." : "")
                  : (p.detail ?? ""),
              ),
      )
      .child(
        h_flex()
          .justify_end()
          .gap(8)
          .text_size(12)
          .child(button("no", "Cancel", t.raised, t.foreground, cancel))
          .when(canConfirm, (el) =>
            el.child(
              button("yes", this.selection ? `Close ${noun}` : "Confirm", t.solid, t.solid_foreground, () =>
                this.yes(),
              ),
            ),
          ),
      );
    const buttons = dialogHints(["horizontal", "Move"], ["pick", "Select"], ["cancel", "Cancel"]);
    const label = [this.review && dialogHints(["vertical", "Review"]), buttons].filter(Boolean).join(" · ");
    return this.keys.frame(body, { fill: true, label });
  }
}
