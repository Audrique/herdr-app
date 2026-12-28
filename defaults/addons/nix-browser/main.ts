import type { AsyncContext, Context, Element } from "gpui-kit";
import { Input, InputState, h_flex, v_flex } from "gpui-base";
import { View, div } from "gpui-kit";
import { checking, layout, run, shared, spaces, theme, window } from "herdr";
import { shown } from "./panel.js";
import { textOption } from "./shared/desktop/host-options.js";
import { DialogKeys, dialogOutline } from "./shared/input/dialog-keys.js";
import { keyName } from "./shared/whistle/keys.js";
import { Preferences } from "./preferences.js";
import { Utility } from "./shared/desktop/utility.js";

declare module "herdr" {
  function editBrowserAddress(): void;
}

function localSpace() {
  if (checking() || !window()?.visible || !shown(layout())) {
    return;
  }
  const space = spaces().find((s) => s.active);
  return space && !space.machine ? space.id : undefined;
}

function owner() {
  const id = localSpace();
  return id && window()?.platform === "linux" ? `${shared("layout")}:${id}` : undefined;
}

export default class Browser extends View {
  declare selected: string;
  declare input: InputState;
  declare editing: boolean;
  declare nav: Utility;
  declare native: boolean;
  declare preferences: Preferences;
  declare settings?: string;
  declare dialog?: DialogKeys;

  init(_props: unknown, cx: AsyncContext) {
    this.preferences = new Preferences(owner);
    if (textOption("part") === "settings") {
      this.dialog = new DialogKeys(cx, "profile");
      this.settings = owner();
      return;
    }
    this.selected = "address";
    // Retire the old mode hint without touching the browser profile.
    if (!checking() && window()?.platform === "linux" && localStorage.getItem("launchMode") === "persistent") {
      localStorage.removeItem("launchMode");
    }
    this.input = InputState.new({ placeholder: "Enter a web address" });
    this.input.on("focus", (_e, cx) => {
      this.selected = "address";
      this.settings = undefined;
      this.editing = true;
      this.nav.input(true);
      cx.notify();
    });
    this.input.on("blur", (_e, cx) => {
      this.editing = false;
      if (!this.native) {
        this.nav.input(false);
      }
      cx.notify();
    });
    this.input.on("submit", (_e, cx) => this.open(cx));
    this.nav = new Utility(
      "browser",
      cx,
      (key, cx) => this.navigate(key, cx),
      (command, cx) => {
        if (command === "native-shown" || command === "native-closed") {
          this.native = command === "native-shown";
          this.input.set_value("");
          this.settings = undefined;
          this.preferences.dismiss();
          this.preferences.warning = undefined;
          this.selected = "address";
          this.nav.input(false);
        } else if (this.native && command === "native-release") {
          this.nav.input(false, "release");
        } else if (this.native && (command === "native-focus" || command === "native-blur")) {
          this.nav.input(command === "native-focus");
        } else if (command.startsWith("edit:") && (this.nav.pane || this.nav.inside) && !this.nav.ownsInput) {
          const space = localSpace();
          if (space && command === `edit:${encodeURIComponent(space)}`) {
            this.edit(cx);
          }
        } else {
          return;
        }
        cx.notify();
      },
    );
  }

  edit(cx: Context) {
    const space = localSpace();
    if (!space) {
      return;
    }
    this.nav.select();
    this.preferences.dismiss();
    this.settings = undefined;
    this.selected = "address";
    if (this.native) {
      cx.spawn(async () => {
        const { editBrowserAddress } = await import("herdr");
        if (this.native && localSpace() === space && !this.nav.ownsInput) {
          editBrowserAddress();
        }
      });
    } else if (owner()) {
      this.input.focus();
      this.input.set_selected_range({ start: 0, end: this.input.value().length });
    } else {
      run("browser.open");
    }
  }

  leave(cx: Context) {
    this.nav.normal();
    this.nav.restoreFocus(this.input);
    cx.notify();
  }

  open(cx: Context) {
    if (this.native || !owner() || this.preferences.choosing || this.settings) {
      return;
    }
    if (!this.input.value().trim()) {
      this.preferences.warning = undefined;
      return this.edit(cx);
    }
    if (this.preferences.open(this.input.value(), cx) && this.editing) {
      this.leave(cx);
    }
    cx.notify();
  }

  activate(id: string, cx: Context) {
    const current = owner();
    if (!current || this.native || this.preferences.choosing) {
      return;
    }
    this.nav.select();
    if (id === "address") {
      return this.edit(cx);
    }
    if (this.editing) {
      this.leave(cx);
    }
    this.preferences.warning = undefined;
    if (id === "settings") {
      this.settings = this.settings === current ? undefined : current;
      this.selected = this.settings ? "profile" : "address";
    } else if (this.settings === current) {
      this.selected = id;
      if (id === "profile") {
        this.preferences.choose(cx);
      } else if (id === "links") {
        this.preferences.toggle();
      }
    }
    cx.notify();
  }

  navigate(key: string, cx: Context) {
    if (!localSpace()) {
      return;
    }
    if (this.preferences.choosing) {
      this.preferences.move(key, cx);
      return;
    }
    if (key === "cancel") {
      return this.settings ? this.activate("settings", cx) : this.nav.back();
    }
    if (this.native || !owner()) {
      if (key === "type" || key === "pick") {
        run("browser.open");
      }
      return;
    }
    if (key === "pick" || (key === "type" && this.selected === "address")) {
      return this.activate(this.selected, cx);
    }
    if (key === "type") {
      return;
    }
    if (this.settings) {
      if (key === "first" || key === "page-up" || key === "up") {
        this.selected = "profile";
      } else if (key === "last" || key === "page-down" || key === "down") {
        this.selected = "links";
      }
    } else if (key === "right" || key === "down" || key === "last") {
      this.selected = "settings";
    } else if (key === "left" || key === "up" || key === "first") {
      this.selected = "address";
    }
    cx.notify();
  }

  render() {
    const t = theme();
    const available = !!localSpace();
    const linux = !!owner();
    if (this.dialog) {
      return linux && this.settings === owner()
        ? this.preferences.dialog(t, this.dialog)
        : div().p(12).child("Return to the original Browser to change its settings.");
    }
    if (this.settings && this.settings !== owner()) {
      this.settings = undefined;
      this.preferences.dismiss();
      this.selected = "address";
    }
    const root = v_flex()
      .id("browser")
      .size_full()
      .min_h(0)
      .overflow_hidden()
      .bg(t.background)
      .text_size(12)
      .text_color(t.foreground);
    if (!available) {
      return this.nav.frame(root.child(div().p(12).text_color(t.muted).child("Open Browser in a local space.")));
    }
    if (this.preferences.choosing) {
      return this.nav.frame(
        root.child(this.preferences.render(t, this.nav, this.selected, (id, cx) => this.activate(id, cx))),
      );
    }
    const mark = (el: Element, id: string) => this.nav.mark(el, this.selected === id);
    const bar = h_flex().flex_none().items_center().p(7).gap(5).border_b(1).border_color(t.border);
    const address = div()
      .id("browser-address")
      .relative()
      .flex_1()
      .min_w(0)
      .h(30)
      .px(8)
      .flex()
      .items_center()
      .rounded(7)
      .bg(t.input)
      .border_1()
      .border_color(this.editing ? t.accent : t.border)
      .cursor_text()
      .on_mouse_down("left", (_e, cx) => cx.stop_propagation());
    if (linux) {
      address.child(Input.new(this.input).flex_1().min_w(0).h_full().text_size(13).text_color(t.foreground));
      if (this.editing) {
        dialogOutline(address, true);
      }
    } else {
      address
        .text_color(t.muted)
        .child("Enter a web address")
        .on_click((_e, cx) => this.edit(cx));
    }
    bar.child(mark(address, "address"));
    if (linux) {
      bar.child(
        mark(
          div()
            .id("browser-settings")
            .size(30)
            .rounded(6)
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .tooltip("Browser settings")
            .accessibility_label("Browser settings")
            .hover((el) => el.bg(t.hover))
            .when(!!this.settings, (el) => el.bg(t.hover))
            .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
            .on_click((_e, cx) => this.activate("settings", cx))
            .text_size(18)
            .child("⋯"),
          "settings",
        ),
      );
    }
    this.nav.bindEditor(root, (_e, cx) => this.leave(cx));
    root
      .on_key_down((e, cx) => {
        if (!this.editing) {
          return;
        }
        const keys = shared("whistle")?.desktop?.browser;
        const key = keyName(e);
        if ((keys?.cancel ?? ["escape"]).includes(key) || (keys?.leave ?? ["ctrl-space"]).includes(key)) {
          cx.stop_propagation();
          this.leave(cx);
        }
      })
      .child(bar);
    if (this.preferences.warning) {
      root.child(div().px(10).py(7).text_color(t.ansi3).whitespace_normal().child(this.preferences.warning));
    }
    if (this.settings) {
      root.child(this.preferences.render(t, this.nav, this.selected, (id, cx) => this.activate(id, cx)));
    }
    return this.nav.frame(root);
  }
}
