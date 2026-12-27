import { blockOptions, textOption, dismiss } from "./shared/desktop/host-options.js";
import type { AsyncContext, Color } from "gpui-kit";
import type { Click } from "../../frontend.js";
import { DialogKeys, dialogHints, dialogOutline } from "./shared/input/dialog-keys.js";
import { selectedRows, VISUAL_ACCENT, VISUAL_BACKGROUND } from "./shared/input/visual-lines.js";
import { View, div } from "gpui-kit";
import { v_flex, h_flex, ScrollHandle } from "gpui-base";
import { readCommand } from "./shared/desktop/options.js";
import { reviewSelection, closeSelection } from "./review.js";
import type { Selection, Review } from "./review.js";
import { run, theme, notify } from "herdr";

const changed = "Selection changed or unavailable. Select again.";

const column = (value: string | number, width: number) => div().w(width).flex_none().text_center().child(String(value));
const name = (label: string) => div().flex_1().min_w(0).truncate().child(label);
const row = () => h_flex().h(26).px(8).items_center().flex_none();

export default class Confirm extends View {
  declare keys: DialogKeys;
  declare selection?: Selection;
  invalid = false;
  declare review?: Review;
  noun = "session";
  count = 0;
  declare scroll?: ScrollHandle;
  at = 0;
  declare submitted?: boolean;

  init(_props: unknown, cx: AsyncContext) {
    const options = blockOptions();
    const selection = closeSelection(options.selection);
    if (selection) {
      this.selection = selection;
      this.count = selectedRows(selection).length;
      this.noun = selection.kind;
      this.review = reviewSelection(selection);
      if (this.review) {
        this.scroll = ScrollHandle.new();
      }
    } else {
      this.invalid = options.selection !== undefined || !readCommand(options.command);
    }
    this.keys = new DialogKeys(cx, this.invalid || (this.selection && !this.review) ? "no" : "yes");
  }

  yes() {
    if (this.submitted || this.invalid) {
      return;
    }
    this.submitted = true;
    const command = readCommand(blockOptions().command);
    dismiss();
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
    if (command) {
      run(command.name, command.args);
    }
  }

  sessionTable(review: Review, scroll: ScrollHandle) {
    const t = theme();
    const { rows, total } = review;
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
          .track_scroll(scroll)
          .children(
            rows.map((item, index) =>
              row()
                .id(`review-${item.id}`)
                .rounded(5)
                .when(index === this.at, (el) => el.bg(VISUAL_BACKGROUND))
                .tooltip(`${item.name} · ${item.id}`)
                .child(name(JSON.stringify(item.name).slice(1, -1)))
                .when(this.noun === "session", (el) => el.child(column(item.tabs ?? 0, 45)))
                .when(showPanes, (el) => el.child(column(item.panes ?? 0, 50)))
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
    const { review, scroll } = this;
    const canConfirm = !this.invalid && (!this.selection || !!review);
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
        scroll:
          review && scroll
            ? (key, cx) => {
                const delta = { up: -1, down: 1, pageup: -5, pagedown: 5 }[key];
                this.at = Math.max(0, Math.min(review.rows.length - 1, this.at + delta));
                scroll.scroll_to_item(this.at);
                cx.notify();
              }
            : undefined,
        activate: (field) => (field === "yes" ? this.yes() : dismiss()),
        cancel: dismiss,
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
              .child(this.selection ? `Close ${this.count} ${noun}?` : (textOption("title") ?? "Are you sure?")),
          ),
      )
      .child(
        review && scroll
          ? this.sessionTable(review, scroll)
          : div()
              .flex_1()
              .min_h(0)
              .overflow_y_scrollbar()
              .text_color(t.muted)
              .child(
                this.selection
                  ? changed + (this.noun === "agent" ? " To skip a helper, also skip its parent." : "")
                  : this.invalid
                    ? changed
                    : (textOption("detail") ?? ""),
              ),
      )
      .child(
        h_flex()
          .justify_end()
          .gap(8)
          .text_size(12)
          .child(button("no", "Cancel", t.raised, t.foreground, dismiss))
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
