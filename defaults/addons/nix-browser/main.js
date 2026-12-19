// biome-ignore lint/style/useNodejsImportProtocol: gpui-shell's module, not Node's
import { writeFile } from "fs/promises";
import { Input, InputState, h_flex, v_flex } from "gpui-base";
import { View, div, image } from "gpui-kit";
import { appHome, checking, exec, focused, layout, readTextFile, run, shared, spaces, theme, window } from "herdr";
import { address, keyEvent, pointer, shown, viewport } from "./panel.js";
import { Utility } from "./utility.js";

const dependencies = "Preview needs Node.js 22+ and google-chrome on PATH. Nothing is installed automatically.";
const failed = "Preview stopped. Check that sandboxed headless Chrome can run, then try again.";

function context() {
  if (checking() || !window()?.visible || !shown(layout())) return;
  const space = spaces().find((s) => s.active);
  if (space && !space.machine) return `${shared("layout")}:${space.id}`;
}

function button(id, label, title, action, t) {
  return div()
    .id(id)
    .flex_none()
    .h(26)
    .min_w(24)
    .px(4)
    .rounded(5)
    .flex()
    .items_center()
    .justify_center()
    .accessibility_label(title)
    .tooltip(title)
    .text_color(action ? t.foreground : t.dim)
    .when(!!action, (el) =>
      el
        .cursor_pointer()
        .hover((s) => s.bg(t.hover))
        .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
        .on_click((_e, cx) => action(cx)),
    )
    .child(label);
}

export default class Browser extends View {
  init(_props, cx) {
    this.page = cx.focus_handle();
    this.input = InputState.new({ placeholder: "localhost:3000" });
    this.input.on("focus", (_e, cx) => {
      this.editing = true;
      this.nav.select();
      cx.notify();
    });
    this.input.on("blur", (_e, cx) => {
      this.editing = false;
      cx.notify();
    });
    this.input.on("submit", (_e, cx) => this.open(cx));
    this.nav = new Utility("browser", cx, (key, cx) => {
      if (key === "enter" && context() && (!this.session || !this.page.is_focused())) this.edit();
      if (key === "cancel") this.leave(cx);
    });
  }

  edit() {
    this.input.focus();
    this.input.set_selected_range({ start: 0, end: this.input.value().length });
  }

  leave(cx) {
    if (this.nav.enabled && shared("whistle")?.mode !== "whistle") run("nix-whistle.mode:whistle");
    this.nav.back();
    const pane = focused()?.pane;
    if (pane) run("pane.focus", { pane });
    else this.input.blur();
    cx.notify();
  }

  open(cx) {
    const owner = context();
    if (!owner || window()?.platform !== "linux" || !this.size) return;
    const url = address(this.input.value());
    if (!url) {
      this.warning = "Use localhost, 127.0.0.1 or [::1] with a port. No credentials.";
      cx.notify();
      return;
    }
    this.warning = null;
    this.nav.select();
    this.page.focus();
    const origin = url.match(/^https?:\/\/[^/?#]+/)[0];
    if (this.session?.owner === owner && this.session.origin === origin) {
      this.queue("open", url);
      cx.notify();
      return;
    }
    if (this.session) this.stop(cx);
    // A nonce names one exclusive mailbox, never a PID or a shared profile.
    const id = Array.from({ length: 24 }, () => Math.floor(Math.random() * 16).toString(16)).join("");
    const s = {
      owner,
      origin,
      id,
      dir: `${appHome()}/.nix-browser-${id}`,
      events: [{ action: "open", data: url }],
      seq: 0,
    };
    this.session = s;
    this.input.set_value(url);
    cx.notify();
    cx.spawn(async (cx) => {
      if (this.session !== s) return;
      if (context() !== owner) return this.stop(cx);
      let message = dependencies;
      try {
        // Static shell program only to retain PATH without passing through
        // NODE_OPTIONS, display, app/Core, proxy, auth or agent variables.
        const result = await exec(
          "/bin/sh",
          [
            "-c",
            'exec env -i PATH="$PATH" node "$@"',
            "nix-browser",
            `${appHome()}/mods/nix-browser/preview.mjs`,
            appHome(),
            id,
          ],
          { cwd: "/", timeout: 600000 },
        );
        if (result.code === 4) message = "Preview expired. Press Go to start a fresh session.";
        else if (![2, 126, 127].includes(result.code)) message = failed;
      } catch {
        /* Missing runtime. Never echo helper diagnostics into the UI. */
      }
      if (this.session === s) this.stop(cx, message);
    });
    cx.spawn(async (cx) => {
      try {
        while (this.session === s) {
          if (context() !== owner) return this.stop(cx);
          const text = await readTextFile(`${s.dir}/state`);
          if (this.session !== s) return;
          if (text && context() === owner) {
            const state = JSON.parse(text);
            if (state.seq === s.seq && (s.events.length || Date.now() >= s.renew)) {
              const batch = { seq: ++s.seq, events: s.events.splice(0), size: this.size };
              s.renew = Date.now() + 1000;
              await writeFile(`${s.dir}/input`, `${JSON.stringify(batch)}\n`);
            }
            if (this.session !== s) return;
            if (state.url !== s.url || state.frame !== s.frame || state.error !== s.error) {
              if (state.url && state.url !== s.url && !this.editing) this.input.set_value(state.url);
              if (state.frame !== s.frame) s.previous = s.frame;
              s.frame = state.frame;
              s.size = state.size;
              s.url = state.url;
              s.error = state.error;
              cx.notify();
            }
          }
          await cx.sleep(55);
        }
      } catch {
        if (this.session === s) this.stop(cx, failed);
      }
    });
  }

  async close() {
    const s = this.session;
    this.session = null;
    this.pressed = false;
    if (s) {
      try {
        await writeFile(`${s.dir}/stop`, "1");
      } catch {
        /* Not up yet or already gone. Lease is the fallback. */
      }
    }
  }

  stop(cx, message) {
    // Invalidate all in-flight callbacks before any asynchronous cleanup.
    this.close();
    this.warning = message;
    if (!message) this.input.set_value("");
    cx.notify();
  }

  queue(action, data) {
    const s = this.session;
    if (!s || s.owner !== context()) return;
    const tail = s.events.at(-1);
    if (
      (action === "resize" && tail?.action === action) ||
      (data?.type === "mouseMoved" && tail?.data?.type === data.type)
    )
      s.events.pop();
    if (s.events.length < 128) s.events.push({ action, data });
  }

  mouse(type, e, cx) {
    const data = pointer(type, e, this.session?.size);
    if (!data) return;
    if (type === "mousePressed") {
      if (this.session.url) this.input.set_value(this.session.url);
      this.warning = null;
      this.nav.select();
      this.page.focus();
      this.pressed = true;
    }
    if (type === "mouseReleased") {
      if (!this.pressed) return;
      this.pressed = false;
    } else if (type !== "mouseMoved") cx.stop_propagation();
    this.queue("mouse", data);
  }

  key(e, cx, up) {
    cx.stop_propagation();
    if (e.keystroke === "ctrl-space") return up ? undefined : this.leave(cx);
    if (e.keystroke === "ctrl-l") return up ? undefined : this.edit();
    if (e.keystroke === "ctrl-r") return up ? undefined : this.queue("reload");
    const data = keyEvent(e, up);
    if (data) this.queue("key", data);
  }

  render() {
    const t = theme();
    const owner = context();
    const s = owner && owner === this.session?.owner ? this.session : null;
    const available = owner && window()?.platform === "linux";
    const go = (cx) => this.open(cx);
    const normal = (_e, cx) => this.leave(cx);
    const controls = h_flex()
      .flex_none()
      .items_center()
      .p(6)
      .gap(2)
      .border_b(1)
      .border_color(t.border)
      .child(button("browser-back", "←", "Back", s?.url && (() => this.queue("back")), t))
      .child(button("browser-forward", "→", "Forward", s?.url && (() => this.queue("forward")), t))
      .child(button("browser-reload", "↻", "Reload", s?.frame && (() => this.queue("reload")), t))
      .child(
        div()
          .id("browser-address")
          .flex_1()
          .min_w(0)
          .h(28)
          .px(7)
          .flex()
          .items_center()
          .rounded(6)
          .bg(t.input)
          .border_1()
          .border_color(this.editing ? t.accent : t.border)
          .cursor_text()
          .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
          .child(Input.new(this.input).flex_1().min_w(0).h_full().text_size(12).text_color(t.foreground)),
      )
      .child(button("browser-go", "Go", "Open local preview", available && go, t))
      .when(!!s, (el) => el.child(button("browser-stop", "×", "End disposable session", (cx) => this.stop(cx), t)));
    const page = div()
      .id("browser-page")
      .relative()
      .flex_1()
      .min_h(0)
      .overflow_hidden()
      .track_focus(this.page)
      .on_size_change((size) => {
        if (size.width <= 0 || size.height <= 0) return;
        this.size = viewport(size);
        if (this.session) this.queue("resize", this.size);
      })
      .on_key_down((e, cx) => this.key(e, cx, false))
      .on_key_up((e, cx) => this.key(e, cx, true))
      .when(!!s?.frame, (el) =>
        el
          .on_mouse_down("left", (e, cx) => this.mouse("mousePressed", e, cx))
          .on_window_mouse_up("left", (e, cx) => this.mouse("mouseReleased", e, cx))
          .on_mouse_move((e, cx) => this.mouse("mouseMoved", e, cx))
          .on_scroll_wheel((e, cx) => this.mouse("mouseWheel", e, cx))
          .children(
            [s.previous, s.frame].filter(Boolean).map((n) =>
              image(`mods/nix-browser-frames-${s.id}/${n % 6}.jpg`)
                .absolute()
                .inset_0()
                .size_full(),
            ),
          ),
      )
      .when(!s?.frame, (el) =>
        el
          .on_mouse_down("left", (_e, cx) => {
            cx.stop_propagation();
            this.edit();
          })
          .child(
            v_flex()
              .p(16)
              .gap(8)
              .child(
                div()
                  .font_semibold()
                  .child(s ? "Starting Chromium…" : "Local Chromium preview"),
              )
              .child(
                div()
                  .text_color(t.muted)
                  .child(
                    !available
                      ? "Open in a local Linux space."
                      : "Enter a loopback address and port, then press Go. Use trusted test pages only. Do not sign in.",
                  ),
              )
              .child(div().text_color(t.dim).child("One origin · 9 min max · hiding the panel discards the session")),
          ),
      );
    const notice = this.warning || s?.error;
    const root = v_flex()
      .id("browser")
      .size_full()
      .min_h(0)
      .overflow_hidden()
      .bg(t.background)
      .text_size(12)
      .text_color(t.foreground)
      .key_context("WhistleEditor")
      .when(!!this.nav.enabled, (el) =>
        el.on_action("nix-whistle.mode:whistle", normal).on_action("nix-whistle.switch-mode", normal),
      )
      .on_key_down((e, cx) => {
        if (e.keystroke === "ctrl-space") {
          cx.stop_propagation();
          this.leave(cx);
        }
      })
      .child(controls)
      .when(!!notice, (el) => el.child(div().px(10).py(6).text_color(t.ansi3).child(notice)))
      .child(page)
      .when(!!s, (el) =>
        el.child(
          div()
            .flex_none()
            .px(9)
            .py(4)
            .text_size(11)
            .text_color(t.muted)
            .child(
              this.nav.inside
                ? "Disposable · Ctrl+L address · Ctrl+Space leave"
                : "Disposable preview · Do not sign in",
            ),
        ),
      );
    return this.nav.frame(this.nav.mark(root, true));
  }
}
