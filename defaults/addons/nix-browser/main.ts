import type { Context, AsyncContext, Element, KeyEvent, Size, FocusHandle } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { PointerEvent } from "./panel.js";
// biome-ignore lint/style/useNodejsImportProtocol: QuickJS provides fs/promises.
import { writeFile } from "fs/promises";
import { Input, InputState, h_flex, v_flex } from "gpui-base";
import { View, div, image } from "gpui-kit";
import { appHome, checking, exec, layout, readTextFile, shared, spaces, theme, window, writeTextFile } from "herdr";
import { address, keyEvent, pointer, sessionKey, shown, viewport } from "./panel.js";
import { dialogOutline } from "./dialog-keys.js";
import { Utility } from "./utility.js";

type Action = ((cx: Context) => void) | null | undefined | false | "" | 0;
type EventData = string | Size | NonNullable<ReturnType<typeof keyEvent>> | NonNullable<ReturnType<typeof pointer>>;
interface PreviewState {
  live: boolean;
  seq: number;
  url: string;
  frame: number;
  size: Size;
  error: string;
}
interface Session extends Partial<PreviewState> {
  id: string;
  dir: string;
  owner: string;
  origin: string;
  events: { action: string; data?: EventData }[];
  seq: number;
  previous?: number;
  renew?: number;
}

const dependencies = "Preview needs Node.js 22+ and google-chrome on PATH. Nothing is installed automatically.";
const failed = "Preview stopped. Check that sandboxed headless Chrome can run, then try again.";
const chromeDenied =
  "Chrome unavailable. Enable chrome://inspect/#remote-debugging and approve the connection in Chrome.";
const chromeAddress = "Your Chrome session requires an HTTPS website. Local previews use a temporary profile.";

// A live mailbox is a link to private tmpfs. Never create missing files:
// after teardown even a late write must not land under the app home.
function send(s: Session, file: string, text: string) {
  const path = `${s.dir}/${file}`;
  return s.live ? writeTextFile(path, text, "") : writeFile(path, text);
}

function context() {
  if (checking()) return;
  const host = window();
  if (!host?.visible || host.platform !== "linux" || !shown(layout())) return;
  const space = spaces().find((s) => s.active);
  if (space && !space.machine) return `${shared("layout")}:${space.id}`;
}

function button(id: string, label: string, title: string, action: Action, t: Theme) {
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
        .on_click((_e, cx) => (action as (cx: Context) => void)(cx)),
    )
    .child(label);
}

export default class Browser extends View {
  declare page: FocusHandle;
  declare selected: string;
  declare input: InputState;
  declare editing: boolean;
  declare returningFocus?: boolean;
  declare nav: Utility;
  declare session?: Session | null;
  declare size?: Size;
  declare warning?: string | null;
  declare pressed: boolean;

  init(_props: unknown, cx: AsyncContext) {
    this.page = cx.focus_handle();
    this.selected = "address";
    this.input = InputState.new({ placeholder: "github.com or localhost:3000" });
    this.input.on("focus", (_e, cx) => {
      this.selected = "address";
      this.returningFocus = false;
      this.editing = true;
      this.nav.input(true);
      cx.notify();
    });
    this.input.on("blur", (_e, cx) => {
      this.editing = false;
      this.syncInput();
      cx.notify();
    });
    this.input.on("submit", (_e, cx) => this.open(cx));
    this.nav = new Utility("browser", cx, (key, cx) => this.navigate(key, cx));
  }

  navigate(key: string, cx: Context) {
    if (key === "cancel") return this.nav.back();
    const owner = context();
    // The old session can outlive its visible frame until the next poll.
    if (!owner || (this.session && this.session.owner !== owner)) return;
    if (key === "page-up" || key === "page-down") {
      if (!this.session?.frame || !this.session.size) return;
      const { width, height } = this.session.size;
      return this.queue("mouse", {
        type: "mouseWheel",
        x: Math.floor(width / 2),
        y: Math.floor(height / 2),
        deltaX: 0,
        deltaY: height * (key === "page-up" ? -0.5 : 0.5),
        modifiers: 0,
      });
    }
    const toolbar = ["address", "go"];
    if (this.session?.url) toolbar.unshift("back", "forward");
    if (this.session?.frame) toolbar.splice(toolbar.indexOf("address"), 0, "reload");
    if (this.session) toolbar.push("stop");
    const index = toolbar.indexOf(this.selected);
    if (key === "first" || (key === "up" && this.selected === "page")) this.selected = "address";
    else if ((key === "down" || key === "last") && this.session?.frame) this.selected = "page";
    else if (index >= 0 && (key === "left" || key === "right"))
      this.selected = toolbar[index + (key === "left" ? -1 : 1)] ?? this.selected;
    else if (key === "pick" || key === "type") {
      if (this.selected === "page" && this.session?.frame) this.focusPage();
      else if (this.selected === "address") this.edit();
      else if (key === "type") return;
      else if (this.selected === "go") this.open(cx);
      else if (this.selected === "stop") this.stop(cx);
      else if (index >= 0) this.queue(this.selected);
    }
    cx.notify();
  }

  focusPage() {
    this.returningFocus = false;
    this.selected = "page";
    this.page.focus();
    this.nav.input(true);
  }

  edit() {
    this.input.focus();
    this.input.set_selected_range({ start: 0, end: this.input.value().length });
  }

  syncInput() {
    // A queued pane.focus or terminal.show may still report the old focus.
    // Re-entering TYPE here would consume the next Whistle key, including Escape.
    const active = this.editing || this.page.is_focused();
    if (active && this.returningFocus) return;
    this.returningFocus = false;
    this.nav.input(active);
  }

  leave(cx: Context) {
    this.returningFocus = true;
    this.nav.normal();
    this.nav.restoreFocus(this.input);
    cx.notify();
  }

  open(cx: Context) {
    const owner = context();
    if (!owner || !this.size || (this.session && this.session.owner !== owner)) return;
    const url = address(this.input.value());
    if (!url) {
      this.warning = "Enter a web address or localhost with a port. No credentials.";
      cx.notify();
      return;
    }
    this.warning = null;
    const origin = sessionKey(url);
    if (this.session?.owner === owner && this.session.origin === origin) {
      this.focusPage();
      this.queue("open", url);
      cx.notify();
      return;
    }
    if (this.session) this.close();
    this.focusPage();
    // A nonce names one exclusive mailbox, never a PID or a shared profile.
    const id = Array.from({ length: 24 }, () => Math.floor(Math.random() * 16).toString(16)).join("");
    const s: Session = {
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
        // Pass only PATH and Chrome's Linux data root. No URL, profile
        // contents, NODE_OPTIONS, display, proxy, auth or agent variables.
        const result = await exec(
          "/bin/sh",
          [
            "-c",
            'exec env -i PATH="$PATH" CHROME_USER_DATA_DIR="${CHROME_USER_DATA_DIR:-${CHROME_CONFIG_HOME:-${XDG_CONFIG_HOME:-$HOME/.config}}/google-chrome}" node "$@"',
            "nix-browser",
            `${appHome()}/mods/nix-browser/preview.mjs`,
            appHome(),
            id,
            origin === "web" ? "web" : "local",
          ],
          { cwd: "/", timeout: 600000 },
        );
        if (result.code === 4) message = "Preview expired. Start a fresh session.";
        else if (result.code === 6) message = "Check Herdr settings.json and /dev/shm (tmpfs required for Chrome).";
        else if (result.code === 7) message = chromeAddress;
        else if (![2, 126, 127].includes(result.code)) message = s.live || result.code === 5 ? chromeDenied : failed;
      } catch {
        /* Missing runtime. Never echo helper diagnostics into the UI. */
      }
      if (this.session === s) this.stop(cx, message);
    });
    cx.spawn(async (cx) => {
      try {
        while (this.session === s) {
          if (context() !== owner) return this.stop(cx);
          // FocusHandle has no blur event. Reconcile modal restoration and
          // clicks away from the page without reclaiming keyboard focus.
          this.syncInput();
          const text = await readTextFile(`${s.dir}/state`);
          if (this.session !== s) return;
          if (text && context() === owner) {
            const state: PreviewState = JSON.parse(text);
            s.live = state.live === true;
            if (state.seq === s.seq && (s.events.length || Date.now() >= s.renew!)) {
              const batch = { seq: ++s.seq, events: s.events.splice(0), size: this.size };
              s.renew = Date.now() + 1000;
              await send(s, "input", `${JSON.stringify(batch)}\n`);
            }
            if (this.session !== s) return;
            if (state.url !== s.url || state.frame !== s.frame || state.error !== s.error) {
              if (state.url && state.url !== s.url && !this.editing) this.input.set_value(state.url);
              const first = !s.frame && state.frame;
              if (state.frame !== s.frame) s.previous = s.frame;
              s.frame = state.frame;
              if (s.live && first && (state.size.width !== this.size!.width || state.size.height !== this.size!.height))
                this.queue("resize", this.size);
              s.size = state.size;
              s.url = state.url;
              s.error = state.error;
              cx.notify();
            }
          }
          await cx.sleep(55);
        }
      } catch {
        if (this.session === s) this.stop(cx, s.live ? chromeDenied : failed);
      }
    });
  }

  async close() {
    const s = this.session;
    this.session = null;
    this.pressed = false;
    if (s) {
      try {
        await send(s, "stop", "1");
      } catch {
        /* Not up yet or already gone. Lease is the fallback. */
      }
    }
  }

  stop(cx: Context, message?: string) {
    // Invalidate all in-flight callbacks before any asynchronous cleanup.
    const live = this.session?.live;
    this.close();
    this.selected = "address";
    if (this.page.is_focused()) this.leave(cx);
    this.warning = message;
    if (!message || live) this.input.set_value("");
    cx.notify();
  }

  queue(action: string, data?: EventData) {
    const s = this.session;
    if (!s || s.owner !== context() || (s.live && !s.frame)) return;
    const tail = s.events.at(-1);
    if (
      (action === "resize" && tail?.action === action) ||
      ((data as { type?: string })?.type === "mouseMoved" &&
        (tail?.data as { type?: string })?.type === (data as { type: string }).type)
    )
      s.events.pop();
    if (s.events.length < 128) s.events.push({ action, data });
  }

  mouse(type: string, e: PointerEvent, cx: Context) {
    if (!this.session?.frame || this.session.owner !== context()) return;
    const data = pointer(type, e, this.session?.size);
    if (!data) return;
    if (type === "mousePressed") {
      if (this.session.url) this.input.set_value(this.session.url);
      this.warning = null;
      this.focusPage();
      this.pressed = true;
    }
    if (type === "mouseReleased") {
      if (!this.pressed) return;
      this.pressed = false;
    } else if (type !== "mouseMoved") cx.stop_propagation();
    this.queue("mouse", data);
  }

  key(e: KeyEvent, cx: Context, up: boolean) {
    cx.stop_propagation();
    if (e.keystroke === "ctrl-space" || e.key === "escape") return up ? undefined : this.leave(cx);
    if (e.keystroke === "ctrl-l") return up ? undefined : this.edit();
    if (e.keystroke === "ctrl-r") return up ? undefined : this.queue("reload");
    const data = keyEvent(e, up);
    if (data) this.queue("key", data);
  }

  render() {
    const t = theme();
    const owner = context();
    const s = owner && owner === this.session?.owner ? this.session : null;
    const available = !!owner;
    const go = (cx: Context) => this.open(cx);
    const normal = (_e: unknown, cx: Context) => this.leave(cx);
    const mark = (el: Element, id: string) => this.nav.mark(el, this.selected === id);
    const control = (id: string, label: string, title: string, action: Action) =>
      mark(button(`browser-${id}`, label, title, action, t), id);
    const controls = h_flex()
      .flex_none()
      .items_center()
      .p(6)
      .gap(2)
      .border_b(1)
      .border_color(t.border)
      .child(control("back", "←", "Back", s?.url && (() => this.queue("back"))))
      .child(control("forward", "→", "Forward", s?.url && (() => this.queue("forward"))))
      .child(control("reload", "↻", "Reload", s?.frame && (() => this.queue("reload"))))
      .child(
        mark(
          div()
            .relative()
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
            .child(Input.new(this.input).flex_1().min_w(0).h_full().text_size(12).text_color(t.foreground))
            .when(!!this.editing, (el) => dialogOutline(el, true)),
          "address",
        ),
      )
      .child(control("go", "Go", "Open address", available && go))
      .when(!!s, (el) =>
        el.child(
          control("stop", "×", s?.live ? "Disconnect and close this Chrome tab" : "End disposable session", (cx) =>
            this.stop(cx),
          ),
        ),
      );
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
            [s!.previous, s!.frame]
              .filter(Boolean)
              .map((n) => image(`.nix-browser-${s!.id}/${n}.jpg`).absolute().inset_0().size_full()),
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
                  .child(s?.live ? "Approve the connection in Chrome…" : s ? "Starting Chromium…" : "Browse the web"),
              )
              .child(
                div()
                  .text_color(t.muted)
                  .child(
                    !available
                      ? "Open in a local Linux space."
                      : s?.live
                        ? "Chrome grants browser-wide debugging access. Herdr uses a new tab in your profile."
                        : "Enter a site like github.com or a local address like localhost:3000. Press Enter to open.",
                  ),
              )
              .when(!s, (el) =>
                el.child(
                  div()
                    .text_color(t.dim)
                    .child(
                      "To use your Chrome sign-ins, turn on Use my Chrome session in Settings → Privacy. Local previews stay separate.",
                    ),
                ),
              ),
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
      .when(!!this.nav.enabled, (el) => this.nav.bindEditor(el, normal))
      .on_key_down((e, cx) => {
        if (e.keystroke === "ctrl-space" || e.key === "escape") {
          cx.stop_propagation();
          this.leave(cx);
        }
      })
      .child(controls)
      .when(!!notice, (el) => el.child(div().px(10).py(6).text_color(t.ansi3).child(notice!)))
      .child(
        mark(
          page.when(!!this.nav.typing && this.selected === "page", (el) => dialogOutline(el, true)),
          "page",
        ),
      )
      .when(!!s, (el) =>
        el.child(
          div()
            .flex_none()
            .px(9)
            .py(4)
            .text_size(11)
            .text_color(t.muted)
            .child(
              s!.live
                ? "Live Chrome · real profile · × disconnect · 9 min max"
                : this.nav.typing
                  ? "Temporary · Ctrl+L address · Ctrl+Space navigate"
                  : "Disposable preview · Do not sign in",
            ),
        ),
      );
    return this.nav.frame(root);
  }
}
