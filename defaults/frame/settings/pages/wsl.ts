import type { Context } from "gpui-kit";
import type { Theme } from "../../../frontend.js";
import type { SettingsUI } from "../ui.js";
import { div, svg } from "gpui-kit";
import { v_flex, h_flex, Popup } from "gpui-base";
import { dialogOutline } from "../shared/input/dialog-keys.js";
import { listIndex, listMotion } from "../shared/input/selection.js";
import { exec } from "herdr";

export class WslPicker {
  readonly ui: SettingsUI;
  open = false;
  at = 0;
  distros: Array<string> = [];
  error: string | null = null;
  constructor(ui: SettingsUI) {
    this.ui = ui;
  }

  async load() {
    try {
      const w = await exec("wsl.exe", ["--list", "--quiet"]);
      if (w.code !== 0) {
        throw new Error(w.stderr || w.stdout || `wsl.exe exited with ${w.code}`);
      }
      this.error = null;
      this.distros = w.stdout
        .split(/\r?\n/)
        .map((s) => s.replaceAll("\0", "").trim())
        .filter(
          (s, i, all) =>
            s &&
            !["docker-desktop", "docker-desktop-data"].includes(s.toLowerCase()) &&
            all.findIndex((d) => d.toLowerCase() === s.toLowerCase()) === i,
        );
    } catch (error) {
      this.error = `Couldn't list WSL distros: ${String(error)}`;
    }
  }

  select(value: string | null, cx: Context) {
    const now = this.ui.store.wsl;
    this.open = false;
    this.ui.keys.handle.focus();
    if (now === value) {
      cx.notify();
      return;
    }
    // Saved at once: the next start applies it, and Setup installs hc or offers a retry there.
    this.ui.store.change(
      (p) => {
        if (value === null) {
          delete p.wsl;
        } else {
          p.wsl = value;
        }
      },
      cx,
      "wsl",
    );
  }

  button(t: Theme) {
    const open = this.open;
    const label = this.ui.store.wsl ? `${this.ui.store.wsl} (WSL)` : "Windows";
    const trigger = h_flex()
      .id("st-wsl-button")
      .min_w(140)
      .px(12)
      .py(5)
      .gap(8)
      .items_center()
      .justify_between()
      .rounded(7)
      .border_1()
      .border_color(open ? t.accent : t.border)
      .bg(t.control)
      .cursor_pointer()
      .hover((s) => s.bg(t.controlHover))
      .child(div().text_size(13).text_color(t.foreground).child(label))
      .child(svg("mods/workspace-chrome/chevron-down.svg").size(12).text_color(t.muted));
    trigger.map(
      this.ui.keys.control("st-wsl-button", (_e, cx) => {
        this.open = !open;
        this.at = this.choices().findIndex(([value]) => value === this.ui.store.wsl);
        if (open) {
          this.ui.keys.handle.focus();
        }
        cx.notify();
      }),
    );
    return Popup.new("st-wsl-popover", trigger).when(open, (el) => el.content(this.list(t)));
  }

  choices() {
    const now = this.ui.store.wsl;
    const distros = [...this.distros];
    if (now && !distros.includes(now)) {
      distros.unshift(now);
    }
    const choices: Array<[string | null, string]> = [
      [null, "Windows"],
      ...distros.map((d): [string, string] => [d, `${d} (WSL)`]),
    ];
    return choices;
  }

  key(key: string, cx: Context) {
    const choices = this.choices();
    if (key === "enter" && choices[this.at]) {
      this.select(choices[this.at][0], cx);
    } else if (listMotion(key)) {
      this.at = listIndex(this.at, key, choices.length);
      cx.notify();
    } else {
      return;
    }
    cx.stop_propagation();
  }

  list(t: Theme) {
    const now = this.ui.store.wsl;
    const choices = this.choices();
    const body = v_flex()
      .id("st-wsl-list")
      .on_mouse_down_out((_e, cx) => {
        this.open = false;
        cx.notify();
      })
      .min_w(140)
      .mt(4)
      .p(4)
      .rounded(8)
      .border_1()
      .border_color(t.border)
      .bg(t.card)
      .shadow_md()
      .children(
        choices.map(([value, label], index) => {
          const on = now === value;
          return h_flex()
            .id(`st-wsl-${value ?? "windows"}`)
            .when(index === this.at, dialogOutline)
            .px(10)
            .py(6)
            .gap(12)
            .items_center()
            .justify_between()
            .rounded(6)
            .cursor_pointer()
            .hover((s) => s.bg(t.rowHover))
            .on_click((_e, cx) => this.select(value, cx))
            .child(
              div()
                .text_size(13)
                .text_color(on ? t.foreground : t.muted)
                .child(label),
            )
            .when(on, (el) => el.child(svg("mods/workspace-chrome/check.svg").size(12).text_color(t.accent)));
        }),
      );
    return this.ui.keys.frame(body, {
      label: [
        ["vertical", "Move"],
        ["pick", "Select"],
      ],
    });
  }
}
