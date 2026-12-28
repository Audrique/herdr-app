import type { Context, AsyncContext, Element, KeyEvent, Size, FocusHandle } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { PointerEvent } from "./panel.js";
import type { BrowserInput, PreviewState } from "../../types/browser.js";
import { Input, InputState, h_flex, v_flex } from "gpui-base";
import { View, div, image } from "gpui-kit";
import {
  appHome,
  checking,
  exec,
  layout,
  readTextFile,
  run,
  shared,
  spaces,
  theme,
  window,
  writeTextFile,
} from "herdr";
import { address, keyEvent, pointer, readPreviewState, sessionKey, shown, viewport } from "./panel.js";
import { dialogOutline } from "./shared/input/dialog-keys.js";
import { keyLabel, keyName } from "./shared/whistle/keys.js";
import { Launcher } from "./launcher.js";
import { Utility } from "./shared/desktop/utility.js";

type Action = ((cx: Context) => void) | null | undefined | false | "" | 0;
interface Session extends Partial<PreviewState> {
  id: string;
  dir: string;
  owner: string;
  origin: string;
  events: Array<BrowserInput>;
  seq: number;
  previous?: number;
  renew?: number;
}

const dependencies = "Preview needs Node.js 22+ and google-chrome on PATH. Nothing is installed automatically.";
const failed = "Preview stopped. Check that sandboxed headless Chrome can run, then try again.";
const chromeDenied =
  "Chrome unavailable. Enable chrome://inspect/#remote-debugging and approve the connection in Chrome.";
const chromeAddress = "Your Chrome session requires an HTTPS website. Local previews use a temporary profile.";

// Both helpers create empty slots. A late write must never recreate a
// mailbox after teardown or land under app home instead of private tmpfs.
async function send(s: Session, file: "stop" | "input", text: string) {
  await writeTextFile(`${s.dir}/${file}`, text, "");
}

const isMotion = (event?: BrowserInput) =>
  event?.action === "mouse" && "type" in event.data && event.data.type === "mouseMoved";

function isHistoryAction(action: string) {
  return action === "back" || action === "forward" || action === "reload";
}

const nativeOnly = (platform = window()?.platform) => platform === "macos" || platform === "windows";
const initialSelection = () => (nativeOnly() ? "persistent" : "address");

function context(native = false) {
  if (checking()) {
    return;
  }
  const host = window();
  if (!host?.visible || (host.platform !== "linux" && !(native && nativeOnly(host.platform))) || !shown(layout())) {
    return;
  }
  const space = spaces().find((s) => s.active);
  if (space && !space.machine) {
    return `${shared("layout")}:${space.id}`;
  }
}

// Older hosts and layouts without managed Whistle have no shortcut
// snapshot. A missing action in a present snapshot is disabled.
const previewDefaults = {
  leave: ["ctrl-space"],
  cancel: ["escape"],
  address: ["ctrl-l"],
  reload: ["ctrl-r"],
  back: ["alt-left"],
  forward: ["alt-right"],
};
const previewKeys = (): Record<string, Array<string>> => shared("whistle")?.desktop?.browser ?? previewDefaults;

function previewAction(event: KeyEvent) {
  const keys = previewKeys();
  const key = keyName(event);
  return Object.keys(previewDefaults).find((action) => keys[action]?.includes(key));
}

function previewHints() {
  const keys = previewKeys();
  const hint = (name: string, label: string) => {
    const key = keys[name]?.[0];
    return key ? keyLabel(key) + " " + label : "";
  };
  return ["Temporary", hint("address", "address"), hint("leave", "navigate") || hint("cancel", "navigate")]
    .filter(Boolean)
    .join(" · ");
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
        .on_click((_e, cx) => {
          if (action) {
            action(cx);
          }
        }),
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
  declare native: boolean;
  declare launcher: Launcher;
  declare previewOwner?: string;

  init(_props: unknown, cx: AsyncContext) {
    this.launcher = new Launcher(context);
    this.page = cx.focus_handle();
    this.selected = initialSelection();
    // Older builds saved focus on the embedded profile as the default action.
    // Retire that hint without touching the profile or the shared browser choice.
    if (!checking() && window()?.platform === "linux" && localStorage.getItem("launchMode") === "persistent") {
      localStorage.removeItem("launchMode");
    }
    this.input = InputState.new({ placeholder: "Website or localhost:3000" });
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
    this.nav = new Utility(
      "browser",
      cx,
      (key, cx) => this.navigate(key, cx),
      (command, cx) => {
        if (command === "native-shown") {
          this.native = true;
          this.previewOwner = undefined;
          this.close();
          this.warning = null;
          this.selected = "persistent";
          this.nav.input(false);
        } else if (command === "native-closed") {
          this.native = false;
          this.selected = initialSelection();
          this.nav.input(false);
        } else if (this.native && (command === "native-focus" || command === "native-blur")) {
          this.nav.input(command === "native-focus");
        } else {
          return;
        }
        cx.notify();
      },
    );
  }

  persistent() {
    // The address and all subsequent interaction belong to the native view.
    if (context(true) && !this.session) {
      run("browser.open");
    }
  }

  activate(id: string, cx: Context) {
    const owner = context();
    if (!owner || this.native || this.launcher.choosing || this.previewOwner || this.session) {
      return;
    }
    this.nav.select();
    this.selected = id;
    if (id === "address") {
      return this.edit();
    }
    if (id === "go") {
      return this.open(cx);
    }
    if (this.editing) {
      this.leave(cx);
    }
    this.launcher.warning = undefined;
    if (id === "profile") {
      this.launcher.choose(cx);
    } else if (id === "links") {
      this.launcher.toggle();
    } else if (id === "persistent") {
      this.persistent();
    } else if (id === "preview") {
      this.previewOwner = owner;
      this.selected = "address";
      this.warning = null;
    }
    cx.notify();
  }

  exitPreview(cx: Context) {
    this.stop(cx);
    this.previewOwner = undefined;
    this.selected = "preview";
    if (this.editing) {
      this.leave(cx);
    }
    cx.notify();
  }

  navigate(key: string, cx: Context) {
    if (key === "cancel" && !this.launcher.choosing) {
      return this.previewOwner && !this.session ? this.exitPreview(cx) : this.nav.back();
    }
    if (this.native || nativeOnly()) {
      if (key === "pick" || key === "type") {
        this.persistent();
      }
      return;
    }
    const owner = context();
    // The old session can outlive its visible frame until the next poll.
    if (!owner || (this.session && this.session.owner !== owner)) {
      return;
    }
    if (!this.previewOwner) {
      if (!this.launcher.choosing && (key === "pick" || (key === "type" && this.selected === "address"))) {
        return this.activate(this.selected, cx);
      }
      this.selected = this.launcher.move(this.selected, key, cx);
      cx.notify();
      return;
    }
    if (this.previewOwner !== owner) {
      return;
    }
    if (key === "page-up" || key === "page-down") {
      if (!this.session?.frame || !this.session.size) {
        return;
      }
      const { width, height } = this.session.size;
      return this.queue({
        action: "mouse",
        data: {
          type: "mouseWheel",
          x: Math.floor(width / 2),
          y: Math.floor(height / 2),
          deltaX: 0,
          deltaY: height * (key === "page-up" ? -0.5 : 0.5),
          modifiers: 0,
        },
      });
    }
    const toolbar = ["address", "go"];
    if (this.session?.url) {
      toolbar.unshift("back", "forward");
    }
    if (this.session?.frame) {
      toolbar.splice(toolbar.indexOf("address"), 0, "reload");
    }
    if (this.session) {
      toolbar.push("stop");
    } else {
      toolbar.unshift("exit");
    }
    const index = toolbar.indexOf(this.selected);
    if (key === "first" || (key === "up" && this.selected === "page")) {
      this.selected = "address";
    } else if ((key === "down" || key === "last") && this.session?.frame) {
      this.selected = "page";
    } else if (index >= 0 && (key === "left" || key === "right")) {
      this.selected = toolbar[index + (key === "left" ? -1 : 1)] ?? this.selected;
    } else if (key === "pick" || key === "type") {
      if (this.selected === "page" && this.session?.frame) {
        this.focusPage();
      } else if (this.selected === "address") {
        this.edit();
      } else if (key === "type") {
        return;
      } else if (this.selected === "go") {
        this.open(cx);
      } else if (this.selected === "stop" || this.selected === "exit") {
        this.exitPreview(cx);
      } else if (index >= 0 && isHistoryAction(this.selected)) {
        this.queue({ action: this.selected });
      }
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
    if (this.native) {
      return;
    }
    // A queued pane.focus or terminal.show may still report the old focus.
    // Re-entering TYPE here would consume the next Whistle key, including Escape.
    const active = this.editing || this.page.is_focused();
    if (active && this.returningFocus) {
      return;
    }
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
    if (this.native) {
      return;
    }
    const owner = context();
    if (!owner || (this.session && this.session.owner !== owner)) {
      return;
    }
    if (!this.previewOwner) {
      if (this.launcher.open(this.input.value(), cx) && this.editing) {
        this.leave(cx);
      }
      cx.notify();
      return;
    }
    if (this.previewOwner !== owner || !this.size) {
      return;
    }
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
      this.queue({ action: "open", data: url });
      cx.notify();
      return;
    }
    if (this.session) {
      this.close();
    }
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
      if (this.session !== s) {
        return;
      }
      if (context() !== owner) {
        return this.stop(cx);
      }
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
          { cwd: "/", timeout: 600_000 },
        );
        if (result.code === 4) {
          message = "Preview expired. Start a fresh session.";
        } else if (result.code === 6) {
          message = "Check Herdr settings.json and /dev/shm (tmpfs required for Chrome).";
        } else if (result.code === 7) {
          message = chromeAddress;
        } else if (![2, 126, 127].includes(result.code)) {
          message = s.live || result.code === 5 ? chromeDenied : failed;
        }
      } catch {
        /* Missing runtime. Never echo helper diagnostics into the UI. */
      }
      if (this.session === s) {
        this.stop(cx, message);
      }
    });
    cx.spawn(async (cx) => {
      try {
        while (this.session === s) {
          if (context() !== owner) {
            return this.stop(cx);
          }
          // FocusHandle has no blur event. Reconcile modal restoration and
          // clicks away from the page without reclaiming keyboard focus.
          this.syncInput();
          const text = await readTextFile(`${s.dir}/state`);
          if (this.session !== s) {
            return;
          }
          if (text && context() === owner) {
            const state = readPreviewState(text);
            s.live = state.live;
            if (state.seq === s.seq && (s.events.length || Date.now() >= (s.renew ?? 0))) {
              const batch = { seq: ++s.seq, events: s.events.splice(0), size: this.size };
              s.renew = Date.now() + 1000;
              await send(s, "input", `${JSON.stringify(batch)}\n`);
            }
            if (this.session !== s) {
              return;
            }
            if (state.url !== s.url || state.frame !== s.frame || state.error !== s.error) {
              if (state.url && state.url !== s.url && !this.editing) {
                this.input.set_value(state.url);
              }
              const first = !s.frame && state.frame;
              if (state.frame !== s.frame) {
                s.previous = s.frame;
              }
              s.frame = state.frame;
              if (
                s.live &&
                first &&
                state.size &&
                this.size &&
                (state.size.width !== this.size.width || state.size.height !== this.size.height)
              ) {
                this.queue({ action: "resize", data: this.size });
              }
              s.size = state.size;
              s.url = state.url;
              s.error = state.error;
              cx.notify();
            }
          }
          await cx.sleep(55);
        }
      } catch {
        if (this.session === s) {
          this.stop(cx, s.live ? chromeDenied : failed);
        }
      }
    });
  }

  close() {
    const s = this.session;
    this.session = null;
    this.pressed = false;
    if (s) {
      send(s, "stop", "1").catch(() => {
        /* Not up yet or already gone. Lease expiry is the fallback. */
      });
    }
  }

  stop(cx: Context, message?: string) {
    // Invalidate all in-flight callbacks before any asynchronous cleanup.
    const live = this.session?.live;
    this.close();
    this.selected = "address";
    if (this.page.is_focused()) {
      this.leave(cx);
    }
    this.warning = message;
    if (!message || live) {
      this.input.set_value("");
    }
    cx.notify();
  }

  queue(event: BrowserInput) {
    const s = this.session;
    if (!s || s.owner !== context() || (s.live && !s.frame)) {
      return;
    }
    const tail = s.events.at(-1);
    if ((event.action === "resize" && tail?.action === "resize") || (isMotion(event) && isMotion(tail))) {
      s.events.pop();
    }
    if (s.events.length < 128) {
      s.events.push(event);
    }
  }

  mouse(type: string, e: PointerEvent, cx: Context) {
    if (!this.session?.frame || this.session.owner !== context()) {
      return;
    }
    const data = pointer(type, e, this.session?.size);
    if (!data) {
      return;
    }
    if (type === "mousePressed") {
      if (this.session.url) {
        this.input.set_value(this.session.url);
      }
      this.warning = null;
      this.focusPage();
      this.pressed = true;
    }
    if (type === "mouseReleased") {
      if (!this.pressed) {
        return;
      }
      this.pressed = false;
    } else if (type !== "mouseMoved") {
      cx.stop_propagation();
    }
    this.queue({ action: "mouse", data });
  }

  key(e: KeyEvent, cx: Context, up: boolean) {
    cx.stop_propagation();
    const action = previewAction(e);
    if (action) {
      if (up || e.is_held) {
        return;
      }
      if (action === "leave" || action === "cancel") {
        return this.leave(cx);
      }
      if (action === "address") {
        return this.edit();
      }
      if (isHistoryAction(action)) {
        this.queue({ action });
      }
      return;
    }
    const data = keyEvent(e, up);
    if (data) {
      this.queue({ action: "key", data });
    }
  }

  render() {
    const t = theme();
    const owner = context();
    const s = owner && owner === this.session?.owner ? this.session : null;
    const available = !!owner;
    const nativeAvailable = !!context(true);
    if (this.previewOwner && this.previewOwner !== owner) {
      this.previewOwner = undefined;
      this.selected = "address";
    }
    const preview = !!this.previewOwner;
    const go = (cx: Context) => {
      if (preview === !!this.previewOwner) {
        this.open(cx);
      }
    };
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
      .when(preview && !s, (el) => el.child(control("exit", "←", "Back to launcher", (cx) => this.exitPreview(cx))))
      .when(!!s, (el) =>
        el
          .child(control("back", "←", "Back", s?.url && (() => this.queue({ action: "back" }))))
          .child(control("forward", "→", "Forward", s?.url && (() => this.queue({ action: "forward" }))))
          .child(control("reload", "↻", "Reload", s?.frame && (() => this.queue({ action: "reload" })))),
      )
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
      .child(
        control(
          "go",
          preview ? (s ? "Go" : "Preview") : "Open",
          preview ? "Open Chrome preview" : "Open a tab in your browser",
          available && go,
        ).when(!preview, (el) =>
          el
            .bg(t.accent)
            .text_color(t.accent_foreground)
            .px(10)
            .hover((style) => style.opacity(0.85)),
        ),
      )
      .when(!!s, (el) =>
        el.child(
          control("stop", "×", s?.live ? "Disconnect and close this Chrome tab" : "End disposable session", (cx) =>
            this.exitPreview(cx),
          ),
        ),
      );
    const persistent = v_flex()
      .p(14)
      .gap(8)
      .mx(12)
      .mt(14)
      .rounded(9)
      .border_1()
      .border_color(t.border)
      .bg(t.popover)
      .child(div().text_size(14).font_semibold().child("Herdr profile"))
      .child(
        div()
          .text_color(t.muted)
          .child(
            nativeAvailable
              ? "Keep site sign-ins across restarts in a separate browser profile. No Chrome connection needed."
              : "Open Browser in a local space to use your Herdr profile.",
          ),
      )
      .when(nativeAvailable, (el) =>
        el.child(
          mark(
            div()
              .id("browser-persistent")
              .relative()
              .h(30)
              .rounded(6)
              .bg(t.accent)
              .text_color(t.accent_foreground)
              .font_semibold()
              .flex()
              .items_center()
              .justify_center()
              .cursor_pointer()
              .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
              .on_click(() => this.persistent())
              .child("Open persistent browser"),
            "persistent",
          ),
        ),
      );
    if (nativeOnly()) {
      return this.nav.frame(v_flex().size_full().text_size(12).text_color(t.foreground).child(persistent));
    }
    const notice = preview ? this.warning || s?.error : this.launcher.warning;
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
        const action = previewAction(e);
        if (action === "leave" || action === "cancel") {
          cx.stop_propagation();
          this.leave(cx);
        }
      })
      .when(!this.launcher.choosing, (el) => el.child(controls))
      .when(!!notice, (el) =>
        el.child(
          div()
            .px(10)
            .py(6)
            .text_color(t.ansi3)
            .child(notice ?? ""),
        ),
      );
    if (!preview && available) {
      return this.nav.frame(
        root.child(this.launcher.render(t, this.nav, this.selected, (id, cx) => this.activate(id, cx))),
      );
    }
    const page = div()
      .id("browser-page")
      .relative()
      .flex_1()
      .min_h(0)
      .overflow_hidden()
      .track_focus(this.page)
      .on_size_change((size) => {
        if (size.width <= 0 || size.height <= 0) {
          return;
        }
        this.size = viewport(size);
        if (this.session) {
          this.queue({ action: "resize", data: this.size });
        }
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
            s
              ? [s.previous, s.frame].flatMap((n) =>
                  n ? [image(`.nix-browser-${s.id}/${n}.jpg`).absolute().inset_0().size_full()] : [],
                )
              : [],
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
                  .child(s?.live ? "Approve the connection in Chrome…" : s ? "Starting Chromium…" : "Chrome preview"),
              )
              .child(
                div()
                  .text_color(t.muted)
                  .child(
                    !available
                      ? "Open in a local Linux space."
                      : s?.live
                        ? "Chrome grants browser-wide debugging access. Herdr uses a new tab in your profile."
                        : "Use the address above to preview a website or localhost:3000. Do not enter passwords here.",
                  ),
              )
              .when(!s, (el) =>
                el.child(
                  div()
                    .text_color(t.dim)
                    .child("Preview uses a temporary profile by default. Local previews always stay separate."),
                ),
              ),
          ),
      );
    root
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
              s?.live
                ? "Live Chrome · real profile · × disconnect · 9 min max"
                : this.nav.typing
                  ? previewHints()
                  : "Disposable preview · Do not sign in",
            ),
        ),
      );
    return this.nav.frame(root);
  }
}
