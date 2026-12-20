import type { Context, AsyncContext, Element, HostValue } from "gpui-kit";
import type { Theme, Click } from "../../frontend.js";
import { DialogKeys, dialogBorder, dialogOutline, neighbor } from "./dialog-keys.js";
import { View, div, image } from "gpui-kit";
import { v_flex, h_flex, InputState, Input, TextareaState, Textarea } from "gpui-base";
import {
  theme,
  props,
  closeOverlay,
  feedbackPreview,
  feedbackPasteImage,
  feedbackPickImages,
  feedbackAttachImages,
  feedbackClearImages,
  sendFeedback,
} from "herdr";

const MAX_SHOTS = 3;

export default class Feedback extends View {
  declare message: TextareaState;
  declare email: InputState;
  declare error: string | null;
  declare shots: string[];
  declare sending: boolean;
  declare sent: boolean;
  declare keys: DialogKeys;

  init(_props: unknown, cx: AsyncContext) {
    this.message = TextareaState.new({
      value: props()?.message ?? "",
      placeholder: "What happened? What did you expect?",
      rows: 4,
    });
    this.email = InputState.new({ placeholder: "Email (optional)" });
    this.message.on("change", (_e, cx) => {
      this.error = null;
      cx.notify();
    });
    this.email.on("change", (_e, cx) => {
      this.error = null;
      cx.notify();
    });
    // A paste with no text: a screenshot, if the clipboard holds one.
    this.message.on("paste_other", (_e, cx) => {
      if (this.shots.length >= MAX_SHOTS) this.error = "Up to 3 screenshots.";
      else this.add([feedbackPasteImage()].filter((image) => !!image));
      cx.notify();
    });
    feedbackClearImages();
    this.shots = [];
    this.sending = false;
    this.sent = false;
    this.error = null;
    this.keys = new DialogKeys(cx, "message", { message: this.message, email: this.email });
    this.message.focus();
  }

  close() {
    closeOverlay(props()?.overlay);
  }

  /** Takes `{ path }`s up to the limit; the first `{ error }` is shown. */
  add(results: ({ path: string; error?: never } | { error: string; path?: never })[]) {
    this.error = null;
    for (const r of results) {
      if (r.error) this.error = r.error;
      else if (this.shots.length >= MAX_SHOTS) this.error = "Up to 3 screenshots.";
      else this.shots.push(r.path!);
    }
  }

  pick(cx: Context) {
    cx.spawn(async (cx) => {
      try {
        this.add(await feedbackPickImages());
      } catch (e) {
        this.error = String((e as Error).message ?? e);
      }
      cx.notify();
    });
  }

  shots_row(t: Theme) {
    const thumb = (path: string, i: number) =>
      div()
        .id(`shot-${i}`)
        .relative()
        .h(72)
        .rounded(6)
        .overflow_hidden()
        .border_1()
        .border_color(t.border)
        .child(image(path).h(72))
        .child(
          div()
            .id(`shot-x-${i}`)
            .absolute()
            .top(4)
            .right(4)
            .size(20)
            .rounded(10)
            .bg(t.raised)
            .text_color(t.foreground)
            .flex()
            .items_center()
            .justify_center()
            .text_size(12)
            .cursor_pointer()
            .on_click((_e, cx) => {
              this.shots.splice(i, 1);
              this.error = null;
              cx.notify();
            })
            .child("×"),
        );
    return h_flex()
      .w_full()
      .gap(8)
      .items_center()
      .children(this.shots.map(thumb))
      .when(this.shots.length < MAX_SHOTS, (el) =>
        el.child(this.button(t, "feedback-add", "Add screenshot", (_e, cx) => this.pick(cx))),
      );
  }

  button(t: Theme, id: string, label: string, action: Click, primary = false, disabled = false) {
    return div()
      .id(id)
      .px(14)
      .py(7)
      .rounded(7)
      .border_1()
      .border_color(this.keys.field === id ? t.accent : t.border)
      .when(this.keys.field === id, dialogOutline)
      .bg(primary && !disabled ? t.accent : t.raised)
      .text_color(primary && !disabled ? t.accent_foreground : t.muted)
      .cursor_pointer()
      .on_click((e, cx) => {
        if (!disabled) action(e, cx);
      })
      .child(label);
  }

  send(body: HostValue, cx: Context) {
    if (this.sending || this.sent) return;
    this.sending = true;
    this.error = null;
    cx.notify();
    cx.spawn(async (cx) => {
      try {
        this.error = await sendFeedback(body, this.shots);
        this.sent = !this.error;
      } catch (e) {
        this.error = String((e as Error).message ?? e);
      }
      this.sending = false;
      cx.notify();
    });
  }

  render(cx: Context) {
    const t = theme();
    const preview = feedbackPreview(this.message.value(), this.email.value(), this.shots.length);
    const body = preview.body;
    const disabled = !preview.available || this.sending || !this.message.value().trim();
    const label = (text: string) => div().text_size(13).text_color(t.muted).child(text);
    const field = (el: Element, id: string) =>
      dialogBorder(
        el
          .w_full()
          .p(10)
          .rounded(7)
          .border_1()
          .border_color(this.keys.field === id ? t.accent : t.border)
          .bg(t.background)
          .text_color(t.foreground)
          .text_size(14),
        this.keys.typing,
        this.keys.field === id,
      );
    const rows = this.sent
      ? [["feedback-cancel"]]
      : [["message"], ...(this.shots.length < MAX_SHOTS ? [["feedback-add"]] : []), ["email"], ["feedback-cancel"]];
    if (!rows.flat().includes(this.keys.field)) this.keys.field = this.sent ? "feedback-cancel" : "email";
    return (
      this.keys
        .bind(v_flex().id("feedback"), (key, cx) => {
          if (key === "escape") return this.close();
          if (this.keys.typing || !key) return;
          if (key === "enter" && this.keys.field === "feedback-cancel") return this.close();
          if (key === "enter" && this.keys.field === "feedback-add") return this.pick(cx);
          this.keys.move(neighbor(rows, this.keys.field, key), cx);
        })
        .w_full()
        .min_h(0)
        .h(650)
        .bg(t.popover)
        .on_drop((e, cx) => {
          if (this.sending || this.sent) return;
          if (this.shots.length >= MAX_SHOTS) this.error = "Up to 3 screenshots.";
          else this.add(feedbackAttachImages(e.paths.slice(0, MAX_SHOTS - this.shots.length)));
          cx.notify();
        })
        // The title drags the window; everything below keeps its presses (selecting text).
        .child(
          h_flex()
            .flex_none()
            .px(24)
            .py(18)
            .gap(12)
            .items_center()
            .cursor_grab()
            .text_size(19)
            .font_semibold()
            .text_color(t.foreground)
            .child("Send feedback")
            .child(this.keys.hint("", !this.sent)),
        )
        .when(!preview.available, (el) =>
          el.child(
            div()
              .flex_none()
              .px(24)
              .pb(12)
              .text_size(13)
              .text_color(t.accent)
              .child("This build was made from source and doesn't send feedback. Use a release build."),
          ),
        )
        .child(
          v_flex()
            .id("feedback-body")
            .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
            .flex_1()
            .flex_shrink(1)
            .min_h(0)
            .overflow_y_scrollbar()
            .px(24)
            .gap(10)
            .when(props()?.from === "agent", (el) =>
              el.child(
                div()
                  .p(10)
                  .rounded(7)
                  .bg(t.raised)
                  .text_color(t.accent)
                  .text_size(14)
                  .child("Drafted by an agent: read it before sending"),
              ),
            )
            .when(this.sent, (el) =>
              el.child(
                div().py(20).text_size(16).text_color(t.foreground).child("Sent. Thanks for helping us improve Herdr."),
              ),
            )
            .when(!this.sent, (el) =>
              el
                .child(label("Your message (up to 4000 characters). Paste or drop screenshots, up to 3."))
                .child(field(Textarea.new(this.message), "message").h(130))
                .child(this.shots_row(t))
                .child(label("Email: only if you want a reply"))
                .child(field(Input.new(this.email), "email").h(40))
                .child(label("What we send: exactly this JSON, plus the screenshots above. No logs or install ID."))
                .child(
                  v_flex()
                    .w_full()
                    .p(10)
                    .rounded(7)
                    .border_1()
                    .border_color(t.border)
                    .bg(t.background)
                    .children(
                      JSON.stringify(body, null, 2)
                        .split("\n")
                        .map((line) => div().text_size(11).line_height("15px").text_color(t.dim).child(line)),
                    ),
                ),
            ),
        )
        .when(Boolean(this.error), (el) =>
          el.child(div().flex_none().px(24).pt(10).text_size(13).text_color(t.accent).child(this.error!)),
        )
        .child(
          h_flex()
            .flex_none()
            .px(24)
            .py(16)
            .gap(10)
            .justify_end()
            .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
            .child(this.button(t, "feedback-cancel", this.sent ? "Done" : "Cancel", () => this.close()))
            .when(!this.sent, (el) =>
              el.child(
                this.button(
                  t,
                  "feedback-send",
                  this.sending ? "Sending…" : "Send",
                  (_e, cx) => this.send(body, cx),
                  true,
                  disabled,
                ),
              ),
            ),
        )
    );
  }
}
