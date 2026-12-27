import { readCommand } from "./shared/desktop/options.js";
import { blockOptions, textOption, dismiss } from "./shared/desktop/host-options.js";
import type { AsyncContext } from "gpui-kit";
import { decisionDialog } from "./shared/input/decision-dialog.js";
import { DialogKeys, dialogBorder } from "./shared/input/dialog-keys.js";
import { View, div } from "gpui-kit";
import { InputState, Input } from "gpui-base";
import { run, theme } from "herdr";

export default class Prompt extends View {
  declare input: InputState;
  declare keys: DialogKeys;

  init(_props: unknown, cx: AsyncContext) {
    const value = textOption("value") ?? "";
    this.input = InputState.new({ value });
    if (value) {
      this.input.set_selected_range({ start: 0, end: value.length });
    }
    this.input.on("submit", () => this.submit());
    this.keys = new DialogKeys(cx, "name", { name: this.input });
    this.input.focus();
    this.keys.autofocus(cx);
  }

  submit() {
    const command = readCommand(blockOptions().command);
    const name = this.input.value();
    dismiss();
    if (command) {
      run(command.name, { ...command.args, name });
    }
  }

  render() {
    const t = theme();
    const hint = textOption("hint") ?? "";
    const { body, footer } = decisionDialog(this.keys, t, {
      id: "prompt",
      title: (textOption("title") ?? "").replace(/^./, (c: string) => c.toUpperCase()),
      input: "name",
      cancel: "pm-cancel",
      accept: { id: "pm-save", label: "Save", run: () => this.submit() },
    });
    const form = body
      .w_full()
      .child(div().pt(16).pb(7).text_size(11.5).text_color(t.dim).child("Name"))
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
      .child(footer.pt(20).text_size(12.5).font_medium());
    return this.keys.frame(form);
  }
}
