import { listMachines } from "./shared/desktop/machines.js";
import { dismiss } from "./shared/desktop/host-options.js";
// First-run welcome over the live app; records finished/skipped in frame.welcomed.

import { dialogKey, withDialogBar } from "./shared/input/dialog-keys.js";
import type { Context, AsyncContext, FocusHandle } from "gpui-kit";
import type { Theme, Click } from "../../frontend.js";
import type { Machine } from "../../types/settings.js";
import { View, div, svg, image } from "gpui-kit";
import { offered } from "./shared/whistle/utilities.js";
import { v_flex, h_flex, Scrollbar } from "gpui-base";
import { spaces, run, theme, setShared, shared, hc, window } from "herdr";

const I = (name: string) => `frame/welcome/${name}.svg`;
const W = (name: string) => `mods/workspace-chrome/${name}.svg`;
const MIGRATE = "Read `herdr-app --skill`, then migrate my keybinds and settings from ~/.config/herdr/config.toml";
// The panels the layout offers (its "panel-body" stack), as the tab bar's buttons.
const panels = () => offered(window()?.platform);

export default class Welcome extends View {
  declare page: number;
  declare machines: Array<Machine>;
  declare copied: string | null;
  declare handle: FocusHandle;

  init(_props: unknown, cx: AsyncContext) {
    this.page = 1;
    this.machines = [];
    this.copied = null;
    this.handle = cx.focus_handle();
    this.handle.focus();
    // It opens while the window is still starting, which takes the keyboard
    // back for its first pane: take it again once that's done.
    cx.timer.after(600, () => this.handle.focus());
    cx.spawn(async (cx) => {
      await this.loadMachines();
      cx.notify();
    });
    // Machines added meanwhile (the Add a machine dialog) appear.
    cx.timer.every(3000, (cx) => {
      if (this.page !== 2) {
        return;
      }
      cx.spawn(async (cx) => {
        await this.loadMachines();
        cx.notify();
      });
    });
  }

  async loadMachines() {
    try {
      const current = await listMachines(hc);
      this.machines = current.filter((m) => !m.temporary);
    } catch {
      this.machines = [];
    }
  }

  done(outcome: string) {
    setShared("frame.welcomed", outcome);
    dismiss();
  }

  start() {
    this.done("finished");
    if (spaces().length === 0) {
      run("space.new");
    }
  }

  para(t: Theme, text: string) {
    return div().w_full().text_size(13).line_height("20px").text_color(t.muted).child(text);
  }

  title(t: Theme, text: string, sub?: string) {
    return v_flex()
      .gap(6)
      .child(div().text_size(18).font_semibold().text_color(t.foreground).child(text))
      .map((el) => (sub ? el.child(this.para(t, sub)) : el));
  }

  button(t: Theme, id: string, label: string, primary: boolean, onClick: Click, icon?: string) {
    return h_flex()
      .id(id)
      .h(34)
      .px(14)
      .gap(8)
      .items_center()
      .rounded(9)
      .cursor_pointer()
      .text_size(13)
      .font_medium()
      .when(primary, (el) =>
        el
          .bg(t.solid)
          .text_color(t.solid_foreground)
          .hover((s) => s.opacity(0.88)),
      )
      .when(!primary, (el) => el.text_color(t.muted).hover((s) => s.text_color(t.foreground).bg(t.hover)))
      .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
      .on_click(onClick)
      .child(label)
      .map((el) => (icon ? el.child(svg(I(icon)).size(14)) : el));
  }

  feature(t: Theme, icon: string, title: string, body: string) {
    return h_flex()
      .gap(12)
      .items_start()
      .child(
        div()
          .flex_none()
          .w(32)
          .h(32)
          .rounded(9)
          .bg(t.raised)
          .border_1()
          .border_color(t.border)
          .flex()
          .items_center()
          .justify_center()
          .child(svg(I(icon)).size(16).text_color(t.accent)),
      )
      .child(
        v_flex()
          .flex_1()
          .min_w(0)
          .gap(3)
          .child(div().text_size(13.5).font_semibold().text_color(t.foreground).child(title))
          .child(this.para(t, body)),
      );
  }

  copyLine(t: Theme, text: string, id = "w-copy") {
    const copied = this.copied === id;
    return v_flex()
      .gap(10)
      .p(12)
      .rounded(10)
      .bg(t.background)
      .border_1()
      .border_color(t.input)
      .child(div().text_size(13).line_height("20px").text_color(t.foreground).child(text))
      .child(
        h_flex().child(
          div()
            .id(id)
            .px(12)
            .py(5)
            .rounded(7)
            .cursor_pointer()
            .text_size(12.5)
            .font_medium()
            .bg(copied ? `${t.ansi2}22` : t.raised)
            .text_color(copied ? t.ansi2 : t.foreground)
            .border_1()
            .border_color(t.border)
            .hover((s) => s.bg(t.hover))
            .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
            .on_click((_e, cx) => {
              cx.write_to_clipboard(text);
              this.copied = id;
              cx.notify();
            })
            .child(copied ? "Copied" : "Copy"),
        ),
      );
  }

  comingFromHerdr(t: Theme) {
    return v_flex()
      .gap(12)
      .p(16)
      .rounded(12)
      .border_1()
      .border_color(t.border)
      .bg(t.raised)
      .child(
        h_flex()
          .gap(10)
          .items_center()
          .child(svg(I("terminal")).size(16).text_color(t.muted))
          .child(div().text_size(13.5).font_semibold().text_color(t.foreground).child("Coming from herdr?")),
      )
      .child(
        this.para(t, "This is a new app on a new core. Your herdr workspaces stay where they are; nothing moves over."),
      )
      .child(this.para(t, "A Space saves a project folder. Each session has its own tabs and terminals."))
      .child(this.para(t, "Want your keybinds and settings carried over? Give your agent this line:"))
      .child(this.copyLine(t, MIGRATE, "w-migrate-copy"));
  }

  // Pages ---------------------------------------------------------------

  pageOne(t: Theme) {
    return v_flex()
      .gap(18)
      .child(
        this.title(
          t,
          "Herdr runs your terminals in the background",
          "The terminals and agents you open here don't live in this window. They run in herdr-core, a small background program on your computer. Close Herdr, update it, or let it crash, and your agents keep working. Open it again and everything is where you left it, as long as the computer is on.",
        ),
      )
      .child(
        this.feature(
          t,
          "bot",
          "Agents tell you when they need you",
          "A ring while one works, \u201cNeeds you\u201d when it asks something, a sound when it finishes.",
        ),
      )
      .child(
        this.feature(
          t,
          "messages",
          "Agents can start helpers",
          "They show up under the agent that started them. Click one to watch it.",
        ),
      )
      .child(
        this.feature(
          t,
          "layers",
          "Your other machines, in the same window",
          "A server or a Mac mini runs its own herdr-core, so its agents keep going even while this laptop sleeps.",
        ),
      )
      .child(this.comingFromHerdr(t));
  }

  machineRow(t: Theme, icon: string, name: string, note: string, ok: boolean) {
    return h_flex()
      .h(42)
      .px(12)
      .gap(10)
      .items_center()
      .border_b(1)
      .border_color(t.border)
      .child(svg(W(icon)).size(15).text_color(t.muted))
      .child(div().flex_1().min_w(0).truncate().text_size(13).text_color(t.foreground).child(name))
      .child(div().text_size(12).text_color(t.dim).child(note))
      .child(
        div()
          .w(8)
          .h(8)
          .rounded(4)
          .bg(ok ? t.ansi2 : t.dim),
      );
  }

  pageTwo(t: Theme) {
    const herd = Boolean(shared("herd.enabled"));
    return v_flex()
      .gap(18)
      .child(
        this.title(
          t,
          "Add your other machines",
          herd
            ? "Set up Your herd to link your computers and phone with end-to-end encryption, or pick a host from your ssh config."
            : "Pick a host from your ssh config. Herdr connects, installs herdr-core there if it's missing, and lists that machine in the sidebar with its own sessions.",
        ),
      )
      .child(
        v_flex()
          .rounded(12)
          .border_1()
          .border_color(t.border)
          .bg(t.background)
          .overflow_hidden()
          .child(this.machineRow(t, "monitor", "This computer", "here", true))
          .children(
            this.machines.map((m) =>
              v_flex()
                .child(
                  this.machineRow(
                    t,
                    "server",
                    m.name,
                    m.state === "connected" ? "connected" : (m.state ?? "offline").replaceAll("_", " "),
                    m.state === "connected",
                  ),
                )
                .when(m.state === "needs_login", (el) =>
                  el.child(
                    v_flex()
                      .p(12)
                      .gap(6)
                      .child(div().text_size(12).text_color(t.blocked).child("needs a login: run"))
                      .child(this.copyLine(t, `hc machine login ${m.name}`, `w-login-copy-${m.name}`)),
                  ),
                ),
            ),
          )
          .child(
            h_flex()
              .id("w-add-machine")
              .h(42)
              .px(12)
              .gap(10)
              .items_center()
              .cursor_pointer()
              .text_size(13)
              .text_color(t.accent)
              .hover((s) => s.bg(t.hover))
              .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
              .on_click(() => run("mod.open", { name: "machine-add" }))
              .child(svg(W("plus")).size(15))
              .child(herd ? "Set up your herd or add a machine" : "Add a machine"),
          ),
      )
      .child(this.para(t, "Not now? Add machine is in the machine menu at the bottom of the sidebar."));
  }

  pageThree(t: Theme) {
    const shortcuts = shared("whistle")?.utilityShortcuts;
    return v_flex()
      .gap(14)
      .child(this.title(t, "Utilities", "Use the buttons beside your tabs to open or close a panel."))
      .children(
        panels().map((p) =>
          h_flex()
            .gap(12)
            .p(10)
            .items_start()
            .child(svg(p.icon).size(16).flex_none().text_color(t.foreground))
            .child(
              v_flex()
                .flex_1()
                .min_w(0)
                .gap(4)
                .child(
                  div()
                    .text_size(13.5)
                    .font_semibold()
                    .text_color(t.foreground)
                    .child(
                      window()?.platform === "linux" && shortcuts?.[p.id]
                        ? p.title + "  ·  " + shortcuts[p.id]
                        : p.title,
                    ),
                )
                .child(this.para(t, p.about)),
            ),
        ),
      );
  }

  pageFour(t: Theme) {
    const linux = window()?.platform === "linux";
    const state = shared("whistle");
    const entry = state?.desktop?.entry ?? "Ctrl+Space";
    const find = state?.desktop?.search ?? (window()?.platform === "macos" ? "⌘F" : "Ctrl+Shift+F");
    const keys = state?.welcome ?? { move: "h j k l", pick: "Enter", type: "i", picker: ":" };
    const instructions = [
      entry && `Press ${entry} to navigate.`,
      keys.move && `${keys.move} to move`,
      keys.pick && `${keys.pick} to select`,
      keys.type && `${keys.type} to type`,
    ].filter(Boolean);
    return v_flex()
      .gap(16)
      .when(linux && !!entry, (el) => el.child(this.title(t, "Whistle", instructions.join("  "))))
      .when(linux && !!entry && !!keys.picker, (el) =>
        el.child(this.para(t, `Press ${keys.picker} in Whistle to find a tab, space or agent.`)),
      )
      .when(!!find, (el) => el.child(this.feature(t, "terminal", "Find text in a terminal", `Press ${find}.`)))
      .child(
        this.para(
          t,
          "Open Settings at the bottom of the sidebar for alerts and machines. Set your terminal font and size in settings.json.",
        ),
      );
  }

  render() {
    const t = theme();
    const pages = [() => this.pageOne(t), () => this.pageTwo(t), () => this.pageThree(t), () => this.pageFour(t)];
    const go = (page: number, cx: Context) => {
      this.page = Math.max(1, Math.min(pages.length, page));
      cx.notify();
    };
    const dots = h_flex()
      .gap(5)
      .children(
        pages.map((_, i) =>
          div()
            .w(i + 1 === this.page ? 16 : 6)
            .h(6)
            .rounded(3)
            .bg(i + 1 === this.page ? t.foreground : t.input),
        ),
      );
    const body = v_flex()
      .id("welcome")
      .track_focus(this.handle)
      .size_full()
      .bg(t.popover)
      .on_key_down((e, cx) => {
        const k = dialogKey(e);
        if (k === "escape") {
          return this.done("skipped");
        }
        if (k === "enter" || k === "right") {
          if (this.page === pages.length) {
            return k === "enter" ? this.start() : undefined;
          }
          go(this.page + 1, cx);
        } else if (k === "left") {
          go(this.page - 1, cx);
        } else {
          return;
        }
        cx.stop_propagation();
      })
      .child(
        h_flex()
          .flex_none()
          .h(52)
          // Only the header drags the window, and only it shows the grab hand.
          .cursor_grab()
          .pl(20)
          .pr(12)
          .gap(10)
          .items_center()
          .border_b(1)
          .border_color(t.border)
          .child(image("frame/welcome/herdr.png").w(24).h(24).rounded(6).flex_none())
          .child(div().text_size(14).font_semibold().text_color(t.foreground).child("Welcome to Herdr"))
          .child(
            div()
              .px(6)
              .py(0.5)
              .rounded(5)
              .border_1()
              .border_color(t.input)
              .text_color(t.muted)
              .text_size(10.5)
              .font_semibold()
              .child("BETA"),
          )
          .child(div().flex_1())
          .child(div().text_size(11.5).text_color(t.dim).child("Drag to move"))
          .child(
            div()
              .id("w-close")
              .w(26)
              .h(26)
              .rounded(7)
              .flex()
              .items_center()
              .justify_center()
              .text_color(t.muted)
              .cursor_pointer()
              .hover((s) => s.bg(t.hover).text_color(t.foreground))
              .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
              .on_click(() => this.done("skipped"))
              .child(svg(W("x")).size(14)),
          ),
      )
      // A bar that always shows: a page taller than the window should look it.
      .child(
        div()
          .relative()
          .flex_1()
          .min_h(0)
          .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
          .child(
            div()
              .id("w-body")
              .size_full()
              .overflow_y_scroll()
              // Padding inside, not on the scroll area: there it counts as
              // content and a page that fits still shows a bar.
              .child(
                div()
                  .px(22)
                  .pt(22)
                  .pb(20)
                  .child(pages[this.page - 1]()),
              ),
          )
          .child(Scrollbar.vertical("w-body").mode("always").absolute().inset_0()),
      )
      .child(
        h_flex()
          .flex_none()
          .px(16)
          .py(12)
          .gap(6)
          .items_center()
          .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
          .border_t(1)
          .border_color(t.border)
          .child(div().pl(6).child(dots))
          .child(div().flex_1())
          .when(this.page > 1, (el) =>
            el.child(this.button(t, "w-back", "Back", false, (_e, cx) => go(this.page - 1, cx))),
          )
          .child(
            this.page < pages.length
              ? this.button(
                  t,
                  "w-next",
                  this.page === 2 && !this.machines.length ? "Not now" : "Next",
                  true,
                  (_e, cx) => go(this.page + 1, cx),
                  "arrow-right",
                )
              : this.button(
                  t,
                  "w-start",
                  spaces().length ? "Done" : "Open a session",
                  true,
                  () => this.start(),
                  "arrow-right",
                ),
          ),
      );
    return withDialogBar(body, {
      fill: true,
      label: [
        ["horizontal", "Page"],
        ["pick", "Continue"],
        ["cancel", "Skip"],
      ],
    });
  }
}
