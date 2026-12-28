import type { Context, Element } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { Utility } from "./shared/desktop/utility.js";
import { Scrollbar, ScrollHandle, h_flex, v_flex } from "gpui-base";
import { div } from "gpui-kit";
import { shared, setShared } from "herdr";
import { isObject } from "./shared/json.js";
import { listIndex } from "./shared/input/selection.js";
import { webAddress } from "./panel.js";

// Private operations on the mounted Linux Browser copy only. Checks, link
// handlers and native-only platforms can still load this module.
declare module "herdr" {
  function openBrowser(url: string): void;
  function browserChoices(): Promise<Array<unknown>>;
}

interface Choice {
  title: string;
  detail: string;
  browser?: string;
  profile?: string;
}

interface Picker {
  owner: string;
  items?: Array<Choice>;
  at: number;
}

function choice(item: unknown): item is Choice {
  return (
    isObject(item) &&
    typeof item.title === "string" &&
    typeof item.detail === "string" &&
    (item.browser === undefined || typeof item.browser === "string") &&
    (item.profile === undefined || typeof item.profile === "string")
  );
}

function preference() {
  const saved = shared("browser");
  return {
    ...(choice(saved) ? saved : { title: "Configured browser", detail: "Current profile" }),
    links: isObject(saved) && saved.links === true,
  };
}

function matches(item: Choice, selected: Choice) {
  return item.browser === selected.browser && item.profile === selected.profile;
}

const rows = ["address", "profile", "links", "persistent", "preview"];

export class Launcher {
  private readonly scroll = ScrollHandle.new();
  private readonly owner: () => string | undefined;
  private picker?: Picker;
  warning?: string;

  constructor(owner: () => string | undefined) {
    this.owner = owner;
  }

  open(value: string, cx: Context) {
    const owner = this.owner();
    if (!owner || this.picker) {
      return false;
    }
    const url = webAddress(value);
    if (url === undefined) {
      this.warning = "Enter a web address without credentials, or leave it blank.";
      return false;
    }
    this.warning = undefined;
    cx.spawn(async (task) => {
      try {
        const { openBrowser } = await import("herdr");
        if (owner === this.owner() && !this.picker) {
          openBrowser(url);
          localStorage.removeItem("launchMode");
        }
      } catch {
        this.warning = "Open Browser in the built-in Desktop layout.";
        task.notify();
      }
    });
    return true;
  }

  choose(cx: Context) {
    const owner = this.owner();
    if (!owner || this.picker) {
      return;
    }
    const picker: Picker = { owner, at: 0 };
    this.picker = picker;
    this.warning = undefined;
    cx.spawn(async (task) => {
      try {
        const { browserChoices } = await import("herdr");
        if (this.picker !== picker || this.owner() !== owner) {
          return;
        }
        const choices = await browserChoices();
        if (this.picker !== picker || this.owner() !== owner) {
          return;
        }
        const saved = preference();
        picker.items = choices.filter(choice);
        picker.at = Math.max(
          0,
          picker.items.findIndex((item) => matches(item, saved)),
        );
        this.scroll.scroll_to_item(picker.at);
      } catch {
        if (this.picker !== picker) {
          return;
        }
        this.picker = undefined;
        this.warning = "Couldn’t list browsers. Try again.";
      }
      task.notify();
    });
    cx.notify();
  }

  private finish(picker: Picker, item: Choice | undefined, cx: Context) {
    if (picker !== this.picker || picker.owner !== this.owner()) {
      return;
    }
    if (item) {
      setShared("browser", { ...item, links: preference().links });
    }
    this.picker = undefined;
    this.scroll.scroll_to_item(0);
    cx.notify();
  }

  get choosing() {
    if (this.picker && this.picker.owner !== this.owner()) {
      this.picker = undefined;
    }
    return !!this.picker;
  }

  toggle() {
    const current = preference();
    setShared("browser", { ...current, links: !current.links });
  }

  move(selected: string, key: string, cx: Context) {
    const picker = this.picker;
    if (picker) {
      if (key === "cancel") {
        this.finish(picker, undefined, cx);
      } else if (picker.items) {
        if (key === "pick") {
          this.finish(picker, picker.items[picker.at], cx);
        } else {
          const step = key === "page-up" ? -5 : key === "page-down" ? 5 : 0;
          picker.at = listIndex(picker.at + step, key, picker.items.length);
          this.scroll.scroll_to_item(picker.at);
        }
      }
      return selected;
    }
    if (key === "right" && selected === "address") {
      return "go";
    }
    if (key === "left" && selected === "go") {
      return "address";
    }
    const at = Math.max(0, rows.indexOf(selected));
    const next = listIndex(at, key === "page-up" ? "first" : key === "page-down" ? "last" : key, rows.length);
    // The address is outside the scrolling list. Two explanatory elements
    // separate the profile and link controls from the in-panel options.
    this.scroll.scroll_to_item(next >= 3 ? next + 1 : Math.max(0, next - 1));
    return at === next && key !== "first" ? selected : rows[next];
  }

  render(t: Theme, nav: Utility, selected: string, activate: (id: string, cx: Context) => void) {
    const saved = preference();
    const picker = this.picker;
    const row = (
      id: string,
      title: string,
      detail: string,
      tag: string,
      action: (cx: Context) => void,
      active: boolean,
    ) =>
      nav.mark(
        v_flex()
          .id(`browser-${id}`)
          .flex_none()
          .rounded(6)
          .px(10)
          .py(9)
          .gap(4)
          .cursor_pointer()
          .hover((el) => el.bg(t.hover))
          .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
          .on_click((_e, cx) => action(cx))
          .child(
            h_flex()
              .gap(6)
              .items_center()
              .child(div().min_w(0).flex_1().truncate().font_medium().text_size(13).child(title))
              .child(div().flex_none().text_color(t.accent).child(tag)),
          )
          .child(div().text_color(t.muted).truncate().tooltip(detail).child(detail)),
        active,
      );
    const list = v_flex()
      .id("browser-options")
      .absolute()
      .inset_0()
      .overflow_y_scroll()
      .track_scroll(this.scroll)
      .p(7)
      .gap(4);
    if (picker) {
      if (picker.items) {
        list.children(
          picker.items.map((item, index) =>
            row(
              `choice-${index}`,
              item.title,
              item.detail,
              matches(item, saved) ? "✓" : "",
              (cx) => this.finish(picker, item, cx),
              picker.at === index,
            ),
          ),
        );
      } else {
        list.child(div().p(10).text_color(t.muted).child("Finding installed browsers…"));
      }
    } else {
      const option = (id: string, title: string, detail: string, tag: string) =>
        row(id, title, detail, tag, (cx) => activate(id, cx), selected === id);
      list
        .child(option("profile", saved.title, saved.detail, "Change ›"))
        .child(
          option(
            "links",
            "Open Herdr links here",
            saved.links ? "Web links use this profile" : "Web links use the system default",
            saved.links ? "On" : "Off",
          ),
        )
        .child(
          div()
            .px(10)
            .py(6)
            .text_color(t.muted)
            .whitespace_normal()
            .child("Leave the address blank to open your browser. Choose Change to pin a profile."),
        )
        .child(div().mt(6).px(10).pt(10).border_t(1).border_color(t.border).text_color(t.dim).child("Inside Herdr"))
        .child(option("persistent", "Open persistent browser", "Separate Herdr profile · X11", "›"))
        .child(option("preview", "Chrome preview", "Temporary by default · 9 min", "›"));
    }
    const root: Element = v_flex().flex_1().min_h(0);
    if (picker) {
      root.child(
        h_flex()
          .id("browser-cancel")
          .flex_none()
          .items_center()
          .p(10)
          .border_b(1)
          .border_color(t.border)
          .cursor_pointer()
          .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
          .on_click((_e, cx) => this.finish(picker, undefined, cx))
          .child(div().font_semibold().child("←  Browser & profile")),
      );
    }
    return root.child(
      div().relative().flex_1().min_h(0).child(list).child(Scrollbar.vertical("browser-options").absolute().inset_0()),
    );
  }
}
