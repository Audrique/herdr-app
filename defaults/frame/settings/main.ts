import { textOption, dismiss } from "./shared/desktop/host-options.js";
import type { Context, AsyncContext, Element } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { Section, Member } from "../../types/settings.js";
import { View, div, image, svg } from "gpui-kit";
import { v_flex, h_flex, Scrollbar, ScrollHandle } from "gpui-base";
import { theme, settings, nextCommand, window } from "herdr";
import { DialogKeys, dialogHints, dialogOutline } from "./shared/input/dialog-keys.js";
import { listIndex, listMotion } from "./shared/input/selection.js";
import { SettingsUI } from "./ui.js";
import { surfaces } from "./shared/appearance/surfaces.js";
import { SettingsStore } from "./store.js";
import { herdEnabled, HerdPage } from "./pages/herd.js";
import { alerts } from "./pages/alerts.js";

const sections = (): Array<{ id: Section; title: string; icon: string }> => [
  { id: "alerts", title: "Alerts", icon: "bell" },
  { id: "machines", title: herdEnabled() ? "Your herd" : "Machines", icon: "server" },
];

export default class Settings extends View {
  readonly store = new SettingsStore();
  declare keys: DialogKeys;
  declare ui: SettingsUI;
  declare devices: HerdPage;
  declare rootScroll: ScrollHandle;
  declare detailScroll: ScrollHandle;
  section: Section | null = null;
  device: Pick<Member, "key" | "name"> | null = null;
  private active = false;

  init(_props: unknown, cx: AsyncContext) {
    this.keys = new DialogKeys(cx, "section");
    this.ui = new SettingsUI(this.keys, this.store);
    this.devices = new HerdPage(this.ui, {
      open: (member, cx) => this.showDevice(member, cx),
      removed: (key, cx) => {
        if (this.device?.key === key) {
          this.leaveDevice(cx);
        }
      },
    });
    this.keys.registerInputs({ name: this.devices.renameInput });
    this.selectSection(textOption("section") ?? "alerts", cx);
    cx.spawn(async (cx) => {
      for (;;) {
        const command = await nextCommand();
        if (command === "focus") {
          this.focus(cx);
        } else if (command.startsWith("section:")) {
          this.selectSection(command.slice(8), cx);
        }
      }
    });
  }

  reload(cx: Context) {
    cx.spawn(async (cx) => {
      await this.store.load();
      cx.notify();
    });
  }

  focus(cx: Context) {
    this.keys.move(this.devices.wsl.open || this.devices.machineEdit ? this.keys.field : "section", cx);
    this.reload(cx);
  }

  selectSection(asked: string, cx: Context) {
    const section = sections().find((option) => option.id === asked)?.id ?? "alerts";
    const previous = this.section;
    this.devices.wsl.open = false;
    this.keys.controls.clear();
    this.device = null;
    this.devices.cancelHerdEdit();
    if (previous !== section) {
      if (previous === "machines") {
        this.devices.leaveHerd();
      }
      this.section = section;
      this.rootScroll?.release();
      this.rootScroll = ScrollHandle.new();
      if (section === "machines") {
        this.devices.enterHerd(cx);
      }
    }
    this.focus(cx);
  }

  showDevice(member: Member, cx: Context) {
    this.devices.cancelHerdEdit();
    this.device = { key: member.key, name: member.name };
    this.detailScroll?.release();
    this.detailScroll = ScrollHandle.new();
    this.keys.move("section", cx);
  }

  leaveDevice(cx: Context) {
    this.device = null;
    this.devices.cancelHerdEdit();
    this.keys.move("section", cx);
  }

  dismiss(cx: Context) {
    if (this.devices.wsl.open) {
      this.devices.wsl.open = false;
    } else if (!this.devices.cancelHerdEdit()) {
      if (this.device) {
        this.leaveDevice(cx);
      } else {
        this.closeWindow();
      }
      return;
    }
    this.keys.move("section", cx);
  }

  key(key: string | undefined, cx: Context) {
    if (!key) {
      return;
    }
    if (key === "escape") {
      this.dismiss(cx);
      cx.stop_propagation();
      return;
    }
    if (this.devices.wsl.open) {
      return this.devices.wsl.key(key, cx);
    }
    if (this.devices.machineEdit) {
      return this.devices.machineKey(key, cx);
    }
    if (this.keys.controlKey(key, cx, "section")) {
      return;
    }
    if (!listMotion(key)) {
      return;
    }
    const options = sections();
    const at = options.findIndex((option) => option.id === this.section);
    const next = options[listIndex(at, key, options.length)].id;
    if (next !== this.section) {
      this.selectSection(next, cx);
    }
  }

  closeWindow() {
    dismiss();
  }

  header(
    t: Theme,
    padding: number,
    detail: Pick<Member, "key" | "name"> | null,
    title: string,
    action: Element | null,
  ) {
    return h_flex()
      .id("st-header")
      .h(48)
      .flex_none()
      .pl(padding)
      .pr(Math.max(10, padding - 10))
      .gap(10)
      .items_center()
      .border_b(1)
      .border_color(t.subtleBorder)
      .on_mouse_down("left", (_e, cx) => this.focus(cx))
      .when(Boolean(detail), (el) =>
        el
          .child(
            h_flex()
              .id("st-device-back")
              .flex_none()
              .h(26)
              .pl(4)
              .pr(8)
              .gap(3)
              .rounded(6)
              .items_center()
              .text_size(12.5)
              .text_color(t.dim)
              .cursor_pointer()
              .role("button")
              .hover((s) => s.bg(t.controlHover).text_color(t.foreground))
              .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
              .on_click((_e, cx) => this.leaveDevice(cx))
              .child(svg("mods/workspace-chrome/chevron-left.svg").size(13))
              .child("Your herd"),
          )
          .child(div().text_size(12.5).text_color(t.dim).child("/")),
      )
      .child(
        div()
          .flex_1()
          .min_w(0)
          .truncate()
          .text_size(detail ? 15 : 17)
          .font_semibold()
          .text_color(t.foreground)
          .child(title),
      )
      .map((el) => (action ? el.child(action) : el))
      .child(
        div()
          .id("st-close")
          .size(26)
          .flex_none()
          .rounded(6)
          .flex()
          .items_center()
          .justify_center()
          .cursor_pointer()
          .text_color(t.dim)
          .hover((s) => s.bg(t.controlHover).text_color(t.foreground))
          .role("button")
          .accessibility_label("Close Settings")
          .tooltip("Close Settings")
          .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
          .on_click(() => this.closeWindow())
          .child(svg("mods/workspace-chrome/x.svg").size(14)),
      );
  }

  navigation(t: Theme, compact: boolean) {
    return v_flex()
      .id("st-nav")
      .flex_none()
      .w(compact ? 144 : 188)
      .h_full()
      .min_h(0)
      .bg(t.rail)
      .border_r(1)
      .border_color(t.subtleBorder)
      .child(
        h_flex()
          .id("st-brand")
          .h(48)
          .flex_none()
          .px(compact ? 12 : 14)
          .items_center()
          .justify_between()
          .gap(8)
          .on_mouse_down("left", (_e, cx) => this.focus(cx))
          .child(
            h_flex()
              .gap(7)
              .items_center()
              .child(image("frame/welcome/herdr.png").size(16).rounded(4).flex_none())
              .child(div().text_size(13).font_semibold().text_color(t.foreground).child("Settings")),
          ),
      )
      .child(
        div()
          .id("st-nav-scroll")
          .flex_1()
          .min_h(0)
          .overflow_y_scrollbar()
          .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
          .child(
            v_flex()
              .min_h_full()
              .px(8)
              .pb(8)
              .gap(2)
              .children(
                sections().map(({ id, title, icon }) => {
                  const selected = id === this.section;
                  return h_flex()
                    .id("st-s-" + id)
                    .relative()
                    .h(30)
                    .flex_none()
                    .gap(9)
                    .px(9)
                    .items_center()
                    .rounded(6)
                    .cursor_pointer()
                    .when(selected, (el) =>
                      el
                        .bg(t.navActive)
                        .font_medium()
                        .child(div().absolute().left(0).top(6).w(2).h(16).rounded(1).bg(t.accent)),
                    )
                    .when(
                      selected && this.keys.field === "section" && !this.devices.machineEdit && !this.devices.wsl.open,
                      dialogOutline,
                    )
                    .when(!selected, (el) => el.hover((s) => s.bg(t.navHover).text_color(t.foreground)))
                    .text_color(selected ? t.foreground : t.muted)
                    .on_click((_e, cx) => this.selectSection(id, cx))
                    .child(
                      svg("frame/settings/" + icon + ".svg")
                        .size(14)
                        .flex_none()
                        .text_color(selected ? t.foreground : t.dim),
                    )
                    .child(div().flex_1().min_w(0).truncate().text_size(13).child(title));
                }),
              ),
          ),
      );
  }

  render(cx: Context) {
    const colors = theme();
    const t: Theme = { ...colors, ...surfaces };
    const active = Boolean(window()?.active && this.keys.handle.is_focused());
    if (active && !this.active) {
      this.reload(cx);
    }
    this.active = active;
    const { width, height } = globalThis.window.viewport_size();
    const zoom = settings().zoom;
    const compact = width / zoom < 700;
    const padding = compact ? 14 : 28;
    const detail = this.device;
    const member = detail && this.devices.herd?.members?.find(({ key }) => key === detail.key);
    this.keys.controls.clear();
    const action = !detail && this.section === "machines" ? this.devices.machineHeaderAction(t) : null;
    const page = detail
      ? member
        ? this.devices.deviceDetail(t, member)
        : this.ui.notice(t, "This device is no longer available.")
      : this.section === "machines"
        ? this.devices.machines(t)
        : alerts(this.ui, t);
    const title = detail
      ? (member?.name ?? detail.name)
      : (sections().find(({ id }) => id === this.section)?.title ?? "Alerts");
    const scrollId = detail ? "st-detail-body" : "st-body";
    const body = this.keys
      .bind(
        h_flex().id("settings"),
        (key, cx) => this.key(key, cx),
        () => this.devices.machineEdit?.action === "rename",
      )
      .when(Boolean(this.devices.wsl.open || this.devices.machineEdit || this.devices.herdConfirm || detail), (el) =>
        el.on_action("overlay.close", (_e, cx) => {
          this.dismiss(cx);
          cx.stop_propagation();
        }),
      )
      .w_full()
      .bg(t.canvas)
      .child(this.navigation(t, compact))
      .child(
        v_flex()
          .id("st-content")
          .when(
            !this.devices.machineEdit &&
              !this.devices.wsl.open &&
              this.keys.field !== "section" &&
              !this.keys.controls.has(this.keys.field),
            dialogOutline,
          )
          .flex_1()
          .min_w(0)
          .h_full()
          .child(this.header(t, padding, detail, title, action))
          .child(
            div()
              .relative()
              .flex_1()
              .min_h(0)
              .id("st-page")
              .on_mouse_down("left", (_e, cx) => {
                if (!this.devices.wsl.open && !this.keys.typing && !this.keys.handle.is_focused()) {
                  this.focus(cx);
                }
                cx.stop_propagation();
              })
              .child(
                div()
                  .id(scrollId)
                  .size_full()
                  .overflow_y_scroll()
                  .track_scroll(detail ? this.detailScroll : this.rootScroll)
                  .child(
                    v_flex()
                      .w_full()
                      .max_w(736)
                      .mx_auto()
                      .px(padding)
                      .py(20)
                      .gap(14)
                      .when(this.store.broken || Boolean(this.store.readError), (el) =>
                        el.child(
                          div()
                            .px(12)
                            .py(8)
                            .rounded(8)
                            .border_1()
                            .border_color(`${t.blocked}45`)
                            .bg(`${t.blocked}12`)
                            .child(
                              this.ui.notice(
                                t,
                                this.store.broken
                                  ? "settings.json has errors. Check settings.error before making changes."
                                  : (this.store.readError ?? ""),
                              ),
                            ),
                        ),
                      )
                      .child(page),
                  ),
              )
              .child(Scrollbar.vertical(scrollId).mode("always").absolute().inset_0()),
          ),
      );
    const browsing = !this.devices.wsl.open && !this.devices.machineEdit;
    const label =
      this.keys.field === "section"
        ? dialogHints(["vertical", "Section"], ["right", "Controls"], ["cancel", "Close"])
        : dialogHints(["vertical", "Move"], ["pick", "Select"], ["left", "Sections"]);
    return this.keys.frame(body, {
      height: Math.max(1, Math.min(740, (height * 0.86) / zoom) - 2),
      label: browsing ? label : undefined,
    });
  }
}
