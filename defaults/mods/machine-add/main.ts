import { connections, shellArg } from "./ssh/connections.js";
import { herdEnabled, blockOptions, textOption } from "./shared/desktop/host-options.js";
import type { Context, AsyncContext } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { Machine } from "../../types/settings.js";
import { View, div, svg } from "gpui-kit";
import { DialogKeys, dialogBorder, dialogOutline } from "./shared/input/dialog-keys.js";
import { neighbor } from "./shared/input/selection.js";
import { v_flex, h_flex, InputState, Input, TextView, ScrollHandle } from "gpui-base";
import { closeOverlay, hc, exec, home, readTextFile, theme, run } from "herdr";
import { surfaces } from "./shared/appearance/surfaces.js";
import { HerdAdd } from "./herd.js";

import { parseConfig } from "./ssh/config.js";
import type { Host } from "./ssh/config.js";

const I = (name: string) => `mods/workspace-chrome/${name}.svg`;

interface Mac {
  name: string;
  core: string;
  opened?: boolean;
}

function advice(t: Theme, title: string, detail: string) {
  return v_flex()
    .mx(10)
    .mb(8)
    .p(12)
    .gap(8)
    .rounded(10)
    .bg(`${t.blocked}14`)
    .border_1()
    .border_color(`${t.blocked}40`)
    .child(div().text_size(12.8).font_semibold().text_color(t.foreground).child(title))
    .child(div().text_size(12.5).line_height("18px").text_color(t.muted).child(detail));
}

export default class MachineAdd extends View {
  declare fromSettings: boolean;
  declare herdOn: boolean;
  declare tab: string;
  declare hosts: Array<Host> | null;
  declare connections: ReturnType<typeof connections>;
  declare input: InputState;
  declare keys: DialogKeys;
  declare scroll: ScrollHandle;
  declare macs: Map<string, Mac>;
  declare herd?: HerdAdd;
  declare copiedCommand?: string;
  declare dismissing: boolean;

  init(_props: unknown, cx: AsyncContext) {
    const options = blockOptions();
    this.fromSettings = options?.from === "settings";
    this.herdOn = herdEnabled();
    this.tab = !this.herdOn || options?.tab === "ssh" ? "ssh" : "herd";
    this.hosts = null;
    this.connections = connections(hc, (target, machine) => this.connected(target, machine));
    this.input = InputState.new({ placeholder: "user@host" });
    this.input.on("change", (_e, cx) => cx.notify());
    this.input.on("submit", (_e, cx) => this.add(this.input.value(), cx));
    this.keys = new DialogKeys(cx, this.tab === "ssh" ? "target" : "herd", { target: this.input });
    this.scroll = ScrollHandle.new();
    this.macs = new Map();
    if (this.tab === "herd") {
      this.herd = new HerdAdd(this, options, cx);
    } else {
      this.keys.autofocus(cx, 150);
    }
    cx.spawn(async (cx) => {
      this.hosts = await parseConfig(await readTextFile(`${home()}/.ssh/config`).catch(() => null));
      await this.connections.refresh();
      cx.notify();
    });
    cx.timer.every(3000, (cx) => {
      if (!this.connections.shouldPoll) {
        return;
      }
      cx.spawn(async (cx) => {
        await this.connections.refresh();
        cx.notify();
      });
    });
  }

  add(target: string, cx: Context) {
    const connect = this.connections.begin(target.trim());
    if (!connect) {
      return;
    }
    this.tab = "ssh";
    cx.notify();
    cx.spawn(async (cx) => {
      await connect();
      cx.notify();
    });
  }

  async connected(target: string, m?: Machine) {
    if (this.input.value().trim() === target) {
      this.input.set_value("");
    }
    if (!m) {
      return;
    }
    const r = await exec("sh", ["-c", 'uname; command -v herdr-core || echo "$HOME/.local/bin/herdr-core"'], {
      on: m.name,
    }).catch(() => null);
    const [os, core] = (r?.stdout ?? "").trim().split("\n");
    if (os === "Darwin") {
      this.macs.set(target, { name: m.name, core: core ?? "~/.local/bin/herdr-core" });
    }
  }

  logoutCard(t: Theme, m: Machine) {
    const command = `sudo loginctl enable-linger -- ${shellArg(m.logout_linger_user ?? "<user>")}`;
    return advice(
      t,
      `Agents on ${m.name} stop when you disconnect`,
      "The server ends your programs when your last login closes, for example when your laptop sleeps.",
    )
      .id(`ma-logout-${m.name}`)
      .child(
        h_flex()
          .gap(8)
          .items_center()
          .child(div().flex_1().min_w(0).text_size(12).text_color(t.foreground).child(command))
          .child(this.copyCommand(t, `ma-logout-copy-${m.name}`, command)),
      );
  }

  copyCommand(t: Theme, id: string, command: string) {
    return div()
      .id(id)
      .px(10)
      .py(4)
      .rounded(6)
      .bg(t.control)
      .text_color(t.foreground)
      .text_size(12)
      .cursor_pointer()
      .hover((s) => s.bg(t.controlHover))
      .on_click((_e, cx) => {
        cx.write_to_clipboard(command);
        this.copiedCommand = command;
        cx.notify();
      })
      .child(this.copiedCommand === command ? "Copied" : "Copy");
  }

  macCard(t: Theme, target: string, mac: Mac) {
    return advice(
      t,
      `${mac.name} is a Mac: allow its folders once`,
      "macOS asks on the Mac's own screen before an agent reads Desktop, Documents or Downloads, and waits until someone answers. Give herdr-core Full Disk Access there and it never asks again: in the list, press + and pick this file:",
    )
      .child(
        div()
          .px(8)
          .py(4)
          .rounded(6)
          .bg(t.canvas)
          .border_1()
          .border_color(t.border)
          .text_size(12)
          .text_color(t.foreground)
          .child(mac.core),
      )
      .child(
        h_flex()
          .gap(8)
          .items_center()
          .child(
            div()
              .id(`ma-mac-${target}`)
              .h(28)
              .px(12)
              .flex()
              .items_center()
              .rounded(7)
              .bg(t.accent)
              .text_color(t.accent_foreground)
              .text_size(12)
              .font_medium()
              .cursor_pointer()
              .hover((s) => s.opacity(0.88))
              .on_click((_e, cx) => {
                exec("open", ["x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles"], {
                  on: mac.name,
                }).catch(() => null);
                mac.opened = true;
                cx.notify();
              })
              .child(`Open the setting on ${mac.name}`),
          )
          .when(Boolean(mac.opened), (el) =>
            el.child(div().text_size(12).text_color(t.dim).child("It's open on the Mac's screen.")),
          ),
      );
  }

  dismiss(cx: Context) {
    if (this.dismissing) {
      return;
    }
    const id = textOption("overlay");
    const finish = () => {
      if (id) {
        closeOverlay(id);
      }
      if (this.fromSettings) {
        run("app.settings", { section: "machines" });
      }
    };
    this.dismissing = true;
    const { herd } = this;
    if (!herd) {
      finish();
      return;
    }
    cx.spawn(async () => {
      await herd.close();
      finish();
    });
    cx.notify();
  }

  close() {
    return this.herd?.close().then(() => {});
  }

  selectTab(tab: string, cx: Context, type = true) {
    if (this.tab === tab) {
      return;
    }
    this.tab = tab;
    this.keys.controls.clear();
    if (tab === "ssh" && !type) {
      this.keys.move("target", cx);
    } else if (tab === "ssh") {
      this.keys.field = "target";
      this.keys.typing = true;
      this.input.focus();
      this.keys.autofocus(cx, 150);
    } else {
      this.input.blur();
      this.keys.move("herd", cx);
      this.herd ??= new HerdAdd(this, {}, cx);
    }
    cx.notify();
  }

  tabs(t: Theme) {
    return h_flex()
      .gap(3)
      .p(3)
      .rounded(8)
      .bg(t.canvas)
      .children(
        [
          ["herd", "Your herd"],
          ["ssh", "Over SSH"],
        ].map(([tab, label]) =>
          h_flex()
            .id("ma-tab-" + tab)
            .flex_1()
            .h(29)
            .gap(7)
            .items_center()
            .justify_center()
            .rounded(6)
            .cursor_pointer()
            .hover((s) => s.bg(t.controlHover))
            .when(this.tab === tab, (el) => el.bg(t.control).text_color(t.foreground))
            .when(tab === "herd" && this.keys.field === "herd", dialogOutline)
            .when(this.tab !== tab, (el) => el.text_color(t.muted))
            .on_click((_e, cx) => this.selectTab(tab, cx))
            .child(div().text_size(13).font_medium().child(label))
            .when(tab === "herd" && this.herd?.status?.joined === false, (el) =>
              el.child(
                div().px(5).rounded(4).bg(`${t.accent}24`).text_color(t.accent).text_size(10).child("Recommended"),
              ),
            ),
        ),
      );
  }

  key({ key }: { key?: string }, cx: Context, hosts?: Array<Host>) {
    if (key === "escape") {
      this.dismiss(cx);
      cx.stop_propagation();
      return;
    }
    if (this.dismissing || this.keys.typing || !key) {
      return;
    }
    if (this.herdOn && this.tab === "herd") {
      if (key === "right") {
        this.selectTab("ssh", cx, false);
        cx.stop_propagation();
      } else if (key === "down" && this.keys.field === "herd") {
        this.keys.controlKey("next", cx, "herd");
      } else {
        this.keys.controlKey(key, cx, "herd");
      }
      return;
    }
    if (!hosts) {
      return;
    }
    if (this.herdOn && key === "left" && this.keys.field !== "add") {
      this.selectTab("herd", cx);
      cx.stop_propagation();
      return;
    }
    const ids = hosts.map((h) => `host:${h.alias}`);
    const field = this.keys.field;
    if (key === "enter") {
      if (ids.includes(field)) {
        this.add(field.slice(5), cx);
      } else if (field === "target" || field === "add") {
        this.add(this.input.value(), cx);
      }
      return;
    }
    const next = neighbor([...ids.map((id) => [id]), ["target", "add"]], field, key);
    if (ids.includes(next)) {
      this.scroll.scroll_to_item(ids.indexOf(next));
    }
    this.keys.move(next, cx);
  }

  message(t: Theme, target: string) {
    const status = this.connections.status(target);
    const text = (status?.message ?? "Connecting…")
      .replaceAll("&", "&amp;")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;");
    const command = status?.command;
    return v_flex()
      .gap(5)
      .child(
        div()
          .text_size(12)
          .text_color(t.danger)
          .child(TextView.html(`ma-message-${target}`, `<span>${text}</span>`).selectable(true)),
      )
      .children(command ? [h_flex().child(this.copyCommand(t, `ma-copy-${target}`, command))] : []);
  }

  row(t: Theme, target: string, label: string, sub: string) {
    const status = this.connections.status(target);
    const machine = this.connections.machine(target);
    const mac = this.macs.get(target);
    const right = machine
      ? h_flex()
          .gap(5)
          .items_center()
          .text_size(12)
          .text_color(t.ansi2)
          .child(svg(I("circle-check")).size(13))
          .child("Added")
      : status && status.kind !== "error"
        ? h_flex()
            .gap(6)
            .items_center()
            .text_size(12)
            .text_color(t.muted)
            .child(svg(I("spinner")).size(12).text_color(t.working).spin(900))
            .child("Connecting")
        : div()
            .id(`ma-add-${target}`)
            .px(10)
            .h(26)
            .flex()
            .items_center()
            .rounded(7)
            .border_1()
            .border_color(t.input)
            .bg(t.control)
            .text_size(12)
            .font_medium()
            .cursor_pointer()
            .hover((s) => s.bg(t.controlHover))
            .on_click((_e, cx) => this.add(target, cx))
            .child("Add");
    const idle = !machine && !status;
    return v_flex()
      .flex_none()
      .child(
        h_flex()
          .id(`ma-row-${target}`)
          .when(this.keys.field === `host:${target}`, (el) => dialogOutline(el.bg(t.selected)))
          .h(40)
          .px(10)
          .gap(10)
          .items_center()
          .rounded(8)
          .when(idle, (el) =>
            el
              .cursor_pointer()
              .hover((s) => s.bg(t.controlHover))
              .on_click((_e, cx) => this.add(target, cx)),
          )
          .child(svg(I("server")).size(15).text_color(t.muted))
          .child(div().flex_none().text_size(13).text_color(t.foreground).child(label))
          .child(
            div()
              .flex_1()
              .min_w(0)
              .truncate()
              .text_size(12)
              .text_color(t.dim)
              .child(sub ?? ""),
          )
          .child(right),
      )
      .when(status?.kind === "error", (el) => el.child(div().px(35).pb(6).child(this.message(t, target))))
      .children(mac ? [this.macCard(t, target, mac)] : [])
      .children(machine?.keeps_running_after_logout === false ? [this.logoutCard(t, machine)] : []);
  }

  ssh(t: Theme, hosts: Array<Host>) {
    const target = this.input.value().trim();
    return v_flex()
      .min_h(0)
      .child(
        div()
          .pt(16)
          .pb(6)
          .text_size(11.5)
          .font_medium()
          .text_color(t.dim)
          .child(this.hosts?.length ? "From your ssh config" : "Your ssh config lists no hosts"),
      )
      .child(
        v_flex()
          .id("ma-hosts")
          .max_h(280)
          .min_h(0)
          .flex_shrink(1)
          .overflow_y_scroll()
          .track_scroll(this.scroll)
          .children(
            this.hosts === null
              ? [div().px(10).py(8).text_size(12.5).text_color(t.dim).child("Reading ~/.ssh/config…")]
              : hosts.map((h) =>
                  this.row(
                    t,
                    h.alias,
                    h.alias,
                    [h.user, h.hostname].filter(Boolean).join("@") ||
                      (h.aliases.length ? `also ${h.aliases.join(", ")}` : ""),
                  ),
                ),
          ),
      )
      .when(this.connections.added.length > 0, (el) =>
        el.child(
          v_flex()
            .id("ma-added")
            .max_h(280)
            .min_h(0)
            .overflow_y_scroll()
            .children(this.connections.added.map((m) => this.row(t, m.target, m.name, m.target))),
        ),
      )
      .child(div().pt(14).pb(6).text_size(11.5).font_medium().text_color(t.dim).child("Or type how ssh reaches it"))
      .child(
        h_flex()
          .gap(8)
          .child(
            dialogBorder(
              Input.new(this.input)
                .flex_1()
                .h(34)
                .px(10)
                .gap(6)
                .items_center()
                .rounded(8)
                .border_1()
                .border_color(this.keys.field === "target" ? t.accent : t.input)
                .bg(t.canvas)
                .text_size(13)
                .text_color(t.foreground),
              this.keys.typing,
              this.keys.field === "target",
            ),
          )
          .child(
            div()
              .id("ma-add-typed")
              .when(this.keys.field === "add", dialogOutline)
              .h(34)
              .px(14)
              .flex()
              .items_center()
              .rounded(8)
              .bg(t.accent)
              .text_color(t.accent_foreground)
              .text_size(12.5)
              .font_medium()
              .when(!target, (el) => el.opacity(0.4))
              .cursor_pointer()
              .hover((s) => s.opacity(0.9))
              .on_click((_e, cx) => this.add(this.input.value(), cx))
              .child("Add"),
          ),
      )
      .when(Boolean(this.connections.status(target)), (el) => el.child(div().pt(6).child(this.message(t, target))));
  }

  render() {
    const colors = theme();
    const t: Theme = { ...colors, ...surfaces };
    const title = this.tab === "ssh" ? "Add a machine" : (this.herd?.title ?? "Add a machine");
    const hosts = this.tab === "ssh" ? (this.hosts ?? []).filter((h) => !this.connections.machine(h.alias)) : [];
    if (this.keys.field.startsWith("host:") && !hosts.some((h) => `host:${h.alias}` === this.keys.field)) {
      this.keys.field = "target";
    }
    this.keys.controls.clear();
    const dialog = this.keys.bind(
      v_flex().id("machine-add"),
      (key, cx) => this.key({ key }, cx, hosts),
      () =>
        !this.dismissing &&
        (this.tab === "ssh" ? this.keys.field === "target" : this.keys.controls.has(this.keys.field)),
    );
    const body = dialog
      .on_action("overlay.close", (_e, cx) => {
        this.dismiss(cx);
        cx.stop_propagation();
      })
      .w_full()
      .min_h(0)
      .max_h(620)
      .overflow_y_scroll()
      .p(16)
      .gap(10)
      .bg(t.canvas)
      .text_color(t.foreground)
      .child(
        h_flex()
          .gap(10)
          .items_center()
          .when(this.fromSettings, (el) =>
            el.child(
              div()
                .id("ma-settings-back")
                .px(8)
                .py(4)
                .rounded(6)
                .text_size(12.5)
                .text_color(t.dim)
                .cursor_pointer()
                .hover((s) => s.bg(t.controlHover).text_color(t.foreground))
                .on_click((_e, cx) => this.dismiss(cx))
                .child(this.herdOn ? "‹ Your herd" : "‹ Machines"),
            ),
          )
          .when(this.fromSettings, (el) => el.child(div().text_size(13).text_color(t.dim).child("/")))
          .child(
            div()
              .flex_1()
              .min_w(0)
              .truncate()
              .text_size(this.fromSettings ? 16 : 20)
              .font_semibold()
              .child(title),
          )
          .child(
            div()
              .id("ma-esc")
              .size(28)
              .min_w(28)
              .rounded(7)
              .flex()
              .items_center()
              .justify_center()
              .text_color(t.dim)
              .cursor_pointer()
              .role("button")
              .accessibility_label("Close Add a machine")
              .hover((s) => s.bg(t.controlHover).text_color(t.foreground))
              .on_click((_e, cx) => this.dismiss(cx))
              .child(svg(I("x")).size(15)),
          ),
      )
      .when(this.dismissing, (el) => el.child(div().text_size(12).text_color(t.muted).child("Closing…")))
      .when(!this.dismissing, (el) =>
        el
          .when(this.herdOn, (row) => row.child(this.tabs(t)))
          .child(this.tab === "herd" && this.herd ? this.herd.render(t) : this.ssh(t, hosts)),
      );
    return this.keys.frame(body);
  }
}
