import { blockOptions, textOption, dismiss } from "./shared/desktop/host-options.js";
import { readCommand } from "./shared/desktop/options.js";
import { View, div, image } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { run, theme } from "herdr";

const DOT: Record<string, string> = { error: "blocked", warning: "working", success: "done", info: "accent" };

export default class Toast extends View {
  declare copied: boolean;

  render() {
    const t = theme();
    const p = blockOptions();
    const body = textOption("body") ?? "";
    const icon = textOption("icon");
    const level = textOption("level") ?? "info";
    const fit = p.fitHeight === true;
    const login = /^([a-z0-9][a-z0-9_.-]{0,31}) needs login; run hc machine login \1$/.exec(body);
    const command = login ? `hc machine login ${login[1]}` : "";
    const text = (value: string) => (fit ? div().child(value) : div().truncate().child(value.split("\n", 1)[0]));
    return h_flex()
      .id("toast")
      .when(fit, (el) => el.w_full().min_h(70).flex_none().py(12))
      .when(!fit, (el) => el.size_full())
      .px(18)
      .gap(12)
      .items_center()
      .bg(t.popover)
      .cursor_pointer()
      .hover((s) => s.bg(t.hover))
      .on_click(() => {
        const action = readCommand(p.action);
        if (action) {
          run(action.name, action.args);
        }
        dismiss();
      })
      .child(
        icon
          ? image(icon).w(18).h(18).flex_none()
          : div()
              .size(8)
              .rounded(4)
              .flex_none()
              .bg(t[DOT[level] ?? "accent"]),
      )
      .child(
        v_flex()
          .flex_1()
          .overflow_hidden()
          .child(
            text(login ? `${login[1]} needs a login: run` : (textOption("title") ?? ""))
              .font_semibold()
              .text_size(13)
              .text_color(t.foreground),
          )
          .when(!login && Boolean(body), (el) => el.child(text(body).text_size(12).text_color(t.muted)))
          .when(Boolean(login), (el) =>
            el.child(
              h_flex()
                .gap(8)
                .items_center()
                .child(
                  div().flex_1().min_w(0).truncate().tooltip(command).text_size(12).text_color(t.muted).child(command),
                )
                .child(
                  div()
                    .id("toast-login-copy")
                    .flex_none()
                    .px(6)
                    .py(3)
                    .rounded(4)
                    .bg(t.raised)
                    .text_size(12)
                    .text_color(t.foreground)
                    .cursor_pointer()
                    .hover((s) => s.bg(t.hover))
                    .on_click((_e, cx) => {
                      cx.stop_propagation();
                      cx.write_to_clipboard(command);
                      this.copied = true;
                      cx.notify();
                    })
                    .child(this.copied ? "Copied" : "Copy"),
                ),
            ),
          ),
      );
  }
}
