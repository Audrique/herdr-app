import { isObject, isArray } from "./shared/json.js";
import { blockOptions, dismiss } from "./shared/desktop/host-options.js";
import type { Context, AsyncContext } from "gpui-kit";
import type { Click } from "../../frontend.js";
import { View, div } from "gpui-kit";
import { DialogKeys, dialogHints, dialogLabel, dialogOutline, managed } from "./shared/input/dialog-keys.js";
import { rowMotion } from "./shared/input/focus.js";
import { listIndex, listMotion, neighbor, ListSelection } from "./shared/input/selection.js";
import { v_flex, h_flex, ScrollHandle } from "gpui-base";
import { run, theme } from "herdr";

interface Closed {
  id: number;
  count: number;
  label: string;
  folder: string;
}
interface Action {
  id: number;
  title: string;
  action: string;
  enabled: boolean;
}

function isAction(item: unknown): item is Action {
  return (
    isObject(item) &&
    typeof item.id === "number" &&
    typeof item.enabled === "boolean" &&
    typeof item.title === "string" &&
    typeof item.action === "string"
  );
}
function isClosed(item: unknown): item is Closed {
  return (
    isObject(item) &&
    typeof item.id === "number" &&
    typeof item.count === "number" &&
    typeof item.folder === "string" &&
    typeof item.label === "string"
  );
}
function historyItems<T>(data: unknown, matches: (item: unknown) => item is T): Array<T> {
  if (!isArray(data)) {
    return [];
  }
  const items: Array<T> = [];
  for (const item of data) {
    if (matches(item)) {
      items.push(item);
    }
  }
  return items;
}

const dispatch = (name: string, args: { entry: number; agent?: string }) => {
  dismiss();
  run(name, args);
};
const undo = (entry: number) => dispatch("app.undo", { entry });
const choices = ({ id: entry, count }: Closed) => {
  const actions = [{ label: "Reopen", click: () => dispatch("app.reopen", { entry }) }];
  if (count === 1) {
    actions.push(
      { label: "Pi…", click: () => dispatch("app.reopen", { entry, agent: "pi" }) },
      { label: "Codex…", click: () => dispatch("app.reopen", { entry, agent: "codex" }) },
    );
  }
  actions.push({ label: "Forget", click: () => dispatch("app.forget_closed", { entry }) });
  return actions;
};

export default class History extends View {
  declare keys: DialogKeys;
  declare scroll: Record<string, ScrollHandle>;
  declare at: Record<string, number>;
  declare choice: number;
  readonly selection = {
    actions: new ListSelection<Action>((row) => String(row.id)),
    // Single-terminal layouts offer additional agent actions before Forget.
    closed: new ListSelection<Closed>((row) => `${row.id}:${row.count}`),
  };

  init(_props: unknown, cx: AsyncContext) {
    this.keys = new DialogKeys(cx, blockOptions().recentlyClosed ? "closed" : "actions");
    this.scroll = { actions: ScrollHandle.new(), closed: ScrollHandle.new() };
    this.at = { actions: 0, closed: 0 };
    this.choice = 0;
  }

  switchTo(tab: string, cx: Context) {
    this.choice = 0;
    this.keys.move(tab, cx);
  }

  render() {
    const t = theme();
    const optionsFromHost = blockOptions();
    const rows = historyItems(optionsFromHost.rows, isAction);
    const closed = historyItems(optionsFromHost.closed, isClosed);
    const page = this.keys.field;
    const showingClosed = page === "closed";
    const items = showingClosed ? closed : rows;
    const enabled = rows.filter((row) => row.enabled);
    this.at.actions = this.selection.actions.reconcile(enabled, this.at.actions);
    this.at.closed = this.selection.closed.reconcile(closed, this.at.closed);
    const available = showingClosed ? closed : enabled;
    const selected = available[this.at[page]];
    const options = selected && "count" in selected ? choices(selected) : [];
    // GPUI can deliver a whole sequence against one frame. Use the live
    // cursor, including its page, and verify the painted ID before dispatch.
    const onKey = (key: string | undefined, cx: Context) => {
      const current = this.keys.field;
      const recent = current === "closed";
      const entries = recent ? closed : enabled;
      const at = this.at[current];
      if (key === "next" || key === "previous") {
        this.switchTo(recent ? "actions" : "closed", cx);
      } else if (key === "right" && !recent) {
        this.switchTo("closed", cx);
      } else if (key === "left" && recent && !this.choice) {
        this.switchTo("actions", cx);
      } else if (key === "enter") {
        const live = blockOptions();
        if (!entries.length) {
          dismiss();
        } else if (recent) {
          const picked = this.selection.closed.pick(historyItems(live.closed, isClosed), at);
          if (picked) {
            choices(picked.item)[this.choice]?.click();
          }
        } else {
          const picked = this.selection.actions.pick(historyItems(live.rows, isAction), at);
          if (picked?.item.enabled) {
            undo(picked.item.id);
          }
        }
      } else if (entries.length && listMotion(key)) {
        const next = listIndex(at, key, entries.length);
        this.at[current] = next;
        // Never carry Forget onto another layout.
        this.choice = 0;
        this.scroll[current].scroll_to_item(recent ? next : rows.indexOf(enabled[next]));
        cx.notify();
      } else if (recent && closed[at] && key && rowMotion(key)) {
        const ids = choices(closed[at]).map(({ label }) => label);
        this.choice = ids.indexOf(neighbor([ids], ids[this.choice], key));
        this.scroll.closed.scroll_to_item(at);
        cx.notify();
      } else {
        return;
      }
      cx.stop_propagation();
    };
    const switchTab = (_e: unknown, cx: Context) => onKey("next", cx);
    const tab = (id: string, label: string) =>
      div()
        .id(`tab-${id}`)
        .px(8)
        .py(4)
        .rounded(6)
        .font_semibold()
        .text_size(15)
        .cursor_pointer()
        .hover((s) => s.bg(t.hover))
        .when(page === id, (el) => el.bg(t.selected).text_color(t.foreground))
        .on_click((_e, cx) => this.switchTo(id, cx))
        .child(label);
    const button = (id: string, label: string, click: Click | null, focused = false) =>
      div()
        .id(id)
        .flex_none()
        .px(10)
        .py(4)
        .rounded(6)
        .text_color(t.dim)
        .when(!!click, (el) =>
          el
            .cursor_pointer()
            .bg(t.raised)
            .text_color(t.accent)
            .hover((s) => s.opacity(0.8))
            .on_click((event, cx) => click?.(event, cx)),
        )
        .when(focused, (el) => dialogOutline(el.bg(t.solid).text_color(t.solid_foreground)))
        .child(label);
    const actionRow = ({ id, title, action, enabled }: Action) =>
      h_flex()
        .flex_none()
        .h(34)
        .items_center()
        .gap(10)
        .when(id === selected?.id, (el) => dialogOutline(el.bg(t.selected)))
        .child(div().flex_1().min_w(0).truncate().text_color(t.foreground).child(title))
        .child(button(`action-${id}`, action, enabled ? () => undo(id) : null));
    const closedRow = (item: Closed) =>
      h_flex()
        .flex_none()
        .h(50)
        .px(6)
        .rounded(6)
        .items_center()
        .gap(6)
        .when(item === selected, (el) => el.bg(t.selected))
        .child(
          v_flex()
            .flex_1()
            .min_w(0)
            .child(div().truncate().text_color(t.foreground).child(item.label))
            .child(
              div()
                .truncate()
                .text_size(12)
                .child(`${item.count} ${item.count === 1 ? "pane" : "panes"} · ${item.folder}`),
            ),
        )
        .children(
          (item === selected ? options : choices(item)).map(({ label, click }, i) =>
            button(`closed-${item.id}-${i}`, label, click, item === selected && i === this.choice),
          ),
        );
    let hint: string;
    if (showingClosed) {
      hint =
        selected && "label" in selected
          ? [
              dialogHints(["vertical", "Layout"], ["horizontal", "Action"], ["pick", options[this.choice].label]),
              selected.label,
            ]
              .filter(Boolean)
              .join(" · ")
          : dialogHints(["pick", "Close"]);
    } else {
      hint =
        selected && "action" in selected
          ? [dialogHints(["pick", selected.action]), selected.title].filter(Boolean).join(" · ")
          : "No undo available";
    }
    // Outside Whistle, reserve Tab here too so ShellRoot doesn't move focus out of the dialog.
    const body = this.keys
      .bind(v_flex().id("history"), onKey)
      .when(!managed(), (el) =>
        el.key_context("WhistleDialog").on_action("dialog.next", switchTab).on_action("dialog.previous", switchTab),
      )
      .size_full()
      .min_h(0)
      .p(18)
      .gap(10)
      .rounded(8)
      .bg(t.popover)
      .text_size(13)
      .text_color(t.muted)
      .child(
        h_flex()
          .items_center()
          .gap(6)
          .child(tab("actions", "Recent actions"))
          .child(tab("closed", "Recently Closed"))
          .child(
            div()
              .flex_1()
              .min_w(0)
              .truncate()
              .text_size(12)
              .child(dialogHints(["next", "Switch"])),
          )
          .child(
            div()
              .id("dismiss")
              .px(8)
              .py(4)
              .cursor_pointer()
              .on_click(() => dismiss())
              .child(["Close", dialogLabel("cancel")].filter(Boolean).join(" · "))
              .when(!selected, dialogOutline),
          ),
      )
      .child(
        showingClosed
          ? "Fresh shells, no command replay. Pi and Codex open conversation pickers for single panes."
          : "This window · newest first. Ended processes cannot be restored.",
      )
      .child(
        v_flex()
          .id(page)
          .flex_1()
          .min_h(0)
          .overflow_y_scrollbar()
          .track_scroll(this.scroll[page])
          .children(
            items.length
              ? showingClosed
                ? closed.map(closedRow)
                : rows.map(actionRow)
              : [div().child(showingClosed ? "No recently closed layouts." : "No management actions yet.")],
          ),
      )
      .child(div().truncate().text_size(12).child(hint));
    return this.keys.frame(body, { fill: true });
  }
}
