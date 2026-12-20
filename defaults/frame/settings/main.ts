import type { Context, AsyncContext, Element, FocusHandle } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { Section, Member, SettingsState } from "../../types/settings.js";
import { View, div, image, svg } from "gpui-kit";
import { v_flex, h_flex, Scrollbar, ScrollHandle } from "gpui-base";
import { theme, settings, updates, props, run, closeOverlay, nextCommand, window } from "herdr";
import { DialogKeys, dialogOutline, listIndex, listMotion } from "./dialog-keys.js";
import { MONO, palette, ui } from "./ui.js";
import { store } from "./store.js";
import { lookPage } from "./pages/look.js";
import { keyboardPage } from "./pages/keyboard.js";
import { herdEnabled, herdPage } from "./pages/herd.js";
import { alertsPage } from "./pages/alerts.js";
import { updatesPage } from "./pages/updates.js";
import { privacyPage } from "./pages/privacy.js";

const sections = (): { id: Section; title: string; icon: string }[] => [
  { id: "look", title: "Look", icon: "palette" },
  ...(window()?.platform === "macos" ? [{ id: "keyboard" as const, title: "Keyboard", icon: "keyboard" }] : []),
  { id: "machines", title: herdEnabled() ? "Your herd" : "Machines", icon: "server" },
  { id: "alerts", title: "Alerts", icon: "bell" },
  { id: "updates", title: "Updates", icon: "refresh" },
  { id: "privacy", title: "Privacy", icon: "shield" },
];

// Object.assign installs the page methods on the prototype below.
type Pages = typeof ui &
  typeof store &
  typeof lookPage &
  typeof keyboardPage &
  typeof herdPage &
  typeof alertsPage &
  typeof updatesPage &
  typeof privacyPage;
type SettingsView = abstract new (...args: ConstructorParameters<typeof View>) => View & SettingsState & Pages;
export default class Settings extends (View as SettingsView) {
  declare keys: DialogKeys;
  declare handle: FocusHandle;
  declare rootScroll: ScrollHandle;
  declare detailScroll: ScrollHandle;

  init(_props: unknown, cx: AsyncContext) {
    this.person = {};
    this.stack = [];
    this.section = null;
    this.picking = null;
    this.initLook();
    this.initHerd();
    this.keys = new DialogKeys(cx, "section", { name: this.renameInput, font: this.fontInput });
    this.handle = this.keys.handle;
    this.selectSection(props()?.section ?? "look", cx);
    cx.spawn(async (cx) => {
      for (;;) {
        const command = await nextCommand();
        if (command === "focus") this.focus(cx);
        else if (command.startsWith("section:")) this.selectSection(command.slice(8), cx);
      }
    });
  }

  reload(cx: Context) {
    cx.spawn(async (cx) => {
      await this.load();
      cx.notify();
    });
  }

  focus(cx: Context) {
    this.keys.move(this.picking || this.machineEdit ? this.keys.field : "section", cx);
    this.reload(cx);
  }

  selectSection(asked: string, cx: Context) {
    const section = sections().some((option) => option.id === asked) ? (asked as Section) : "look";
    const previous = this.section;
    this.picking = null;
    this.keys.controls.clear();
    this.stack.length = 0;
    this.cancelHerdEdit();
    if (previous !== section) {
      if (previous === "machines") this.leaveHerd();
      if (previous === "updates") this.stopUpdateCheck();
      this.section = section;
      this.rootScroll?.release();
      this.rootScroll = ScrollHandle.new();
      if (section === "machines") this.enterHerd(cx);
    }
    this.focus(cx);
  }

  pushDevice(member: Member, cx: Context) {
    this.cancelHerdEdit();
    this.stack.push({ key: member.key, name: member.name });
    this.detailScroll?.release();
    this.detailScroll = ScrollHandle.new();
    this.keys.move("section", cx);
  }

  popPage(cx: Context) {
    this.stack.pop();
    this.cancelHerdEdit();
    this.keys.move("section", cx);
  }

  dismiss(cx: Context) {
    if (this.picking) this.picking = null;
    else if (!this.cancelHerdEdit()) {
      if (this.stack.length) this.popPage(cx);
      else this.closeWindow();
      return;
    }
    this.keys.move("section", cx);
  }

  key(key: string, cx: Context) {
    if (key === "escape") {
      this.dismiss(cx);
      cx.stop_propagation();
      return;
    }
    if (this.picking === "wsl") return this.wslKey(key, cx);
    if (this.picking) return this.fontKey?.(key, cx);
    if (this.machineEdit) return this.machineKey(key, cx);
    if (this.keys.controlKey(key, cx, "section")) return;
    if (!listMotion(key)) return;
    const options = sections();
    const at = options.findIndex((option) => option.id === this.section);
    const next = options[listIndex(at, key, options.length)].id;
    if (next !== this.section) this.selectSection(next, cx);
  }

  closeWindow() {
    closeOverlay(props().overlay);
  }

  header(
    t: Theme,
    padding: number,
    detail: Pick<Member, "key" | "name"> | undefined,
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
              .on_click((_e, cx) => this.popPage(cx))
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
      .when(Boolean(action), (el) => el.child(action!))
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
    const u = updates();
    const waiting = Boolean(
      u.app.ready ||
        (u.app.available && !(u.mode === "auto" && u.app.downloading)) ||
        (u.core.ready && !u.core.managed),
    );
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
          )
          .when(Boolean(u.app.version), (el) =>
            el.child(div().text_size(10.5).font_family(MONO).text_color(t.dim).child(u.app.version)),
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
                      selected && this.keys.field === "section" && !this.machineEdit && !this.picking,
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
                    .child(div().flex_1().min_w(0).truncate().text_size(13).child(title))
                    .when(id === "updates" && waiting, (el) =>
                      el.child(div().w(7).h(7).flex_none().rounded_full().bg(t.accent)),
                    );
                }),
              )
              .child(div().flex_1())
              .child(
                div()
                  .mt(8)
                  .pt(6)
                  .border_t(1)
                  .border_color(t.subtleBorder)
                  .child(
                    h_flex()
                      .id("st-feedback")
                      .h(28)
                      .px(9)
                      .gap(8)
                      .items_center()
                      .rounded(6)
                      .text_size(12)
                      .text_color(t.dim)
                      .cursor_pointer()
                      .role("button")
                      .hover((s) => s.bg(t.navHover).text_color(t.foreground))
                      .on_click(() => run("app.feedback"))
                      .child(svg("frame/welcome/messages.svg").size(13))
                      .child("Send feedback"),
                  ),
              ),
          ),
      );
  }

  render(cx: Context) {
    const colors = theme();
    const t: Theme = { ...colors, ...palette(colors) };
    const active = Boolean(window()?.active && this.handle.is_focused());
    if (active && !this.active) this.reload(cx);
    this.active = active;
    const { width, height } = globalThis.window.viewport_size();
    const zoom = settings().zoom;
    const compact = width / zoom < 700;
    const padding = compact ? 14 : 28;
    const detail = this.stack.at(-1);
    const member = detail && this.herd?.members?.find(({ key }) => key === detail.key);
    this.keys.controls.clear();
    const action = !detail && this.section === "machines" ? this.machineHeaderAction(t) : null;
    const page = detail
      ? member
        ? this.deviceDetail(t, member)
        : this.notice(t, "This device is no longer available.")
      : this[this.section ?? "look"](t, cx);
    const title = detail
      ? (member?.name ?? detail.name)
      : (sections().find(({ id }) => id === this.section)?.title ?? "Look");
    const scrollId = detail ? "st-detail-body" : "st-body";
    const body = this.keys
      .bind(
        h_flex().id("settings"),
        (key, cx) => this.key(key!, cx),
        () => this.picking === "font" || this.picking === "ui_font" || this.machineEdit?.action === "rename",
      )
      .when(Boolean(this.picking || this.machineEdit || this.herdConfirm || detail), (el) =>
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
            !this.machineEdit &&
              !this.picking &&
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
                if (!this.picking && !this.keys.typing && !this.handle.is_focused()) this.focus(cx);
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
                      .when(this.broken || Boolean(this.readError), (el) =>
                        el.child(
                          div()
                            .px(12)
                            .py(8)
                            .rounded(8)
                            .border_1()
                            .border_color(`${t.blocked}45`)
                            .bg(`${t.blocked}12`)
                            .child(
                              this.notice(
                                t,
                                this.broken
                                  ? "settings.json has errors. Check settings.error before making changes."
                                  : this.readError!,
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
    const browsing = !this.picking && !this.machineEdit;
    const label =
      this.keys.field === "section"
        ? "j/k  Section · l  Controls · Esc  Close"
        : "j/k  Move · Enter  Select · h  Sections";
    return this.keys.frame(body, {
      height: Math.max(1, Math.min(740, (height * 0.86) / zoom) - 2),
      label: browsing ? label : undefined,
    });
  }
}

Object.assign(Settings.prototype, ui, store, lookPage, keyboardPage, herdPage, alertsPage, updatesPage, privacyPage);
