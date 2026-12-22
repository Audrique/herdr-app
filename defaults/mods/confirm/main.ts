// Asks before something destructive, e.g. "Close space?". Opened as a
// dialog with props { title, detail, command: { name, args } }.
// Enter confirms (runs the command), Esc cancels.

import type { AsyncContext, Color } from "gpui-kit";
import type { Click } from "../../frontend.js";
import { DialogKeys, dialogOutline } from "./dialog-keys.js";
import { selectedRows } from "./visual-lines.js";
import { View, div } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { run, props, closeOverlay, theme, spaces, panes, machines, notify } from "herdr";

// Match AppWindow::ask_close's session scope. Keep the native check at
// dispatch time and Recently Closed eligibility for each reviewed session.
function reviewSessions(ids: string[]) {
  if (!ids.length) return;
  const live = new Map(spaces().map((s) => [s.id, s]));
  const ready = new Set(
    machines()
      .filter((m) => m.layout === "ready")
      .map((m) => m.name),
  );
  const all = panes();
  const commands = [];
  const lines = [];
  let total = 0;
  for (const id of ids) {
    const space = live.get(id);
    if (!space || !ready.has(space.machine)) return;
    const tabs = new Set(space.tabs.map((t) => t.id));
    const affected = all.filter((p) => tabs.has(p.tab)).map((p) => [p.tab, p.pane, p.terminal]);
    if (!tabs.size || affected.length !== space.tabs.reduce((n, t) => n + t.panes, 0)) return;
    const terminals = affected.filter(([, , address]) => address !== null).length;
    const detail = `${space.name} · tabs: ${tabs.size}\nPanes: ${affected.length} · Terminals to end: ${terminals}`;
    commands.push({ id, confirmed: ["space.close", id, id, detail, affected] });
    lines.push(
      `${JSON.stringify(space.name)} (${id}) · ${tabs.size} tab${tabs.size === 1 ? "" : "s"} · ${affected.length} pane${affected.length === 1 ? "" : "s"} · ${terminals} terminal${terminals === 1 ? "" : "s"}`,
    );
    total += terminals;
  }
  const detail = `Terminals to end: ${total}. Saved Spaces and files stay in place.\n\n${lines.join("\n")}`;
  return { commands, detail };
}

const changed = "A session changed or is unavailable. Select the sessions again.";

export default class Confirm extends View {
  declare keys: DialogKeys;
  declare ids?: string[];
  declare review?: ReturnType<typeof reviewSessions>;
  declare submitted?: boolean;

  init(_props: unknown, cx: AsyncContext) {
    const selection = props()?.sessions;
    if (selection) {
      this.ids = selectedRows(selection);
      this.review = reviewSessions(this.ids);
    }
    this.keys = new DialogKeys(cx, selection && !this.review ? "no" : "yes");
  }

  yes() {
    if (this.submitted) return;
    this.submitted = true;
    const p = props();
    closeOverlay(p.overlay);
    if (this.ids) {
      // Check the whole batch before sending even the first close.
      if (!this.review || JSON.stringify(this.review) !== JSON.stringify(reviewSessions(this.ids)))
        return notify({ title: "No sessions closed", body: changed, level: "warning" });
      for (const args of this.review.commands) run("space.close", args);
      return;
    }
    run(p.command.name, p.command.args ?? {});
  }

  render() {
    const t = theme();
    const p = props() ?? {};
    const cancel = () => closeOverlay(p.overlay);
    const canConfirm = !this.ids || !!this.review;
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
              .child(
                this.ids
                  ? `Close ${this.ids.length} session${this.ids.length === 1 ? "" : "s"}?`
                  : (p.title ?? "Are you sure?"),
              ),
          ),
      )
      .child(
        div()
          .flex_1()
          .min_h(0)
          .overflow_y_scrollbar()
          .text_color(t.muted)
          .child(this.ids ? (this.review?.detail ?? changed) : (p.detail ?? "")),
      )
      .child(
        h_flex()
          .justify_end()
          .gap(8)
          .text_size(12)
          .child(button("no", "Cancel", t.raised, t.foreground, cancel))
          .when(canConfirm, (el) =>
            el.child(
              button(
                "yes",
                this.ids ? (this.ids.length === 1 ? "Close session" : "Close sessions") : "Confirm",
                t.solid,
                t.solid_foreground,
                () => this.yes(),
              ),
            ),
          ),
      );
    return this.keys.frame(body, { fill: true, label: "h/l  Move · Enter  Select · Esc  Cancel" });
  }
}
