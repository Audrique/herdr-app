import { readCommand } from "./shared/desktop/options.js";
import { blockOptions, textOption, dismiss } from "./shared/desktop/host-options.js";
// A text prompt. Enter saves, Esc cancels.
import type { AsyncContext } from "gpui-kit";
import type { Click } from "../../frontend.js";
import { DialogKeys, dialogBorder, dialogOutline } from "./shared/input/dialog-keys.js";
import { View, div } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { run, theme } from "herdr";

export default class Prompt extends View {
  declare text: string;
  declare input: InputState;
  declare keys: DialogKeys;

  init(_props: unknown, cx: AsyncContext) {
    this.text = textOption("value") ?? "";
    this.input = InputState.new({ value: this.text });
    if (this.text) {
      this.input.set_selected_range({ start: 0, end: this.text.length });
    }
    this.input.on("change", (_e, cx) => {
      this.text = this.input.value();
      cx.notify();
    });
    this.input.on("submit", () => this.submit());
    this.keys = new DialogKeys(cx, "name", { name: this.input });
    this.input.focus();
    this.keys.autofocus(cx);
  }

  submit() {
    const command = readCommand(blockOptions().command);
    dismiss();
    if (command) {
      run(command.name, { ...command.args, name: this.text });
    }
  }

  render() {
    const t = theme();
    const hint = textOption("hint") ?? "";
    const label = (text: string) => div().pt(16).pb(7).text_size(11.5).text_color(t.dim).child(text);
    const button = (id: string, text: string, primary: boolean, action: Click) =>
      h_flex()
        .id(id)
        .h(32)
        .px(14)
        .items_center()
        .rounded(8)
        .border_1()
        .border_color(primary ? t.solid : t.input)
        .bg(primary ? t.solid : t.raised)
        .text_color(primary ? t.solid_foreground : t.foreground)
        .text_size(12.5)
        .font_medium()
        .cursor_pointer()
        .when(this.keys.field === id, (el) => dialogOutline(el.bg(t.selected).text_color(t.foreground)))
        .hover((s) => s.opacity(0.88))
        .on_click(action)
        .child(text);
    const body = this.keys
      .popup(v_flex().id("prompt"), {
        rows: [["name"], ["pm-cancel", "pm-save"]],
        activate: (field) => (field === "pm-cancel" ? dismiss() : this.submit()),
        cancel: dismiss,
      })
      .w_full()
      .min_h(0)
      .p(18)
      .bg(t.popover)
      .text_color(t.foreground)
      .child(
        h_flex()
          .items_center()
          .child(
            div()
              .flex_1()
              .text_size(15)
              .font_semibold()
              .child((textOption("title") ?? "").replace(/^./, (c: string) => c.toUpperCase())),
          ),
      )
      .child(label("Name"))
      .child(
        dialogBorder(
          Input.new(this.input)
            .h(36)
            .px(10)
            .rounded(9)
            .border_1()
            .border_color(this.keys.field === "name" ? t.accent : t.input)
            .bg(t.background)
            .text_size(12.8)
            .text_color(t.foreground),
          this.keys.typing,
          this.keys.field === "name",
        ),
      )
      .when(Boolean(hint), (el) => el.child(div().pt(6).text_size(11.5).text_color(t.dim).child(hint)))
      .child(
        h_flex()
          .pt(20)
          .gap(8)
          .justify_end()
          .child(button("pm-cancel", "Cancel", false, dismiss))
          .child(button("pm-save", "Save", true, () => this.submit())),
      );
    return this.keys.frame(body);
  }
}
