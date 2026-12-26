import { checkCore, coreData, coreIssue, herdFailure, herdStatus, listMachines, unsupported } from "../core-results.js";
import type { Context, Task } from "gpui-kit";
import type { Theme } from "../../../frontend.js";
import type { Machine, Member, HerdStatus } from "../../../types/settings.js";
import type { SettingsUI } from "../ui.js";
import { WslPicker } from "./wsl.js";
import { dismiss } from "../host-options.js";
import { div, svg } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { MONO } from "../ui.js";
import { dialogBorder, dialogOutline } from "../dialog-keys.js";
import { neighbor } from "../selection.js";
import { hc, run, machines, settings, shared, openOverlay, window } from "herdr";

async function herdCommand(args: Array<string>) {
  checkCore(await hc(["--json", ...args]));
}

function accessLabel(member: Member) {
  return member.outbound === "everyone" && !member.expires_at ? "Full access" : "Limited access";
}

function herdAddAction(status: HerdStatus | null | undefined) {
  if (!status || status.error || status.equivocated || ["removed", "equivocated"].includes(status.sync_state)) {
    return null;
  }
  if (status.joined === false) {
    return "setup";
  }
  if (
    status.joined &&
    status.admin &&
    status.sync_state === "connected" &&
    !["cut", "expired"].includes(status.relay_state)
  ) {
    return "invite";
  }
  return null;
}

export const herdEnabled = () => Boolean(shared("herd.enabled"));

interface Navigation {
  open(member: Member, cx: Context): void;
  removed(key: string, cx: Context): void;
}
export class HerdPage {
  private readonly ui: SettingsUI;
  private readonly navigation: Navigation;
  readonly wsl: WslPicker;
  readonly renameInput = InputState.new();
  machineList: Array<Machine> | null = null;
  readonly machineBusy: Record<string, string> = {};
  readonly machineResults: Record<string, { message: string; ok: boolean }> = {};
  machineError?: string | null;
  machineNotice?: string;
  private machineLoad?: Promise<void> | null;
  private machinePoll?: Task | null;
  machineEdit?: { machine: string; name: string; action: string } | null;
  private copyReset?: Task | null;
  copied?: string | null;
  herd?: HerdStatus | null;
  herdBusy = false;
  readonly herdErrors: Record<string, string> = {};
  herdConfirm?: string | null;

  constructor(ui: SettingsUI, navigation: Navigation) {
    this.ui = ui;
    this.navigation = navigation;
    this.wsl = new WslPicker(ui);
    this.renameInput.on("change", (_e, cx) => {
      if (this.machineEdit?.action === "rename") {
        this.machineEdit.name = this.renameInput.value();
      }
      cx.notify();
    });
    this.renameInput.on("submit", (_e, cx) => {
      const edit = this.machineEdit;
      if (edit?.action === "rename") {
        this.machineAction(edit.machine, "rename", cx, edit.name);
      }
    });
  }

  enterHerd(cx: Context) {
    cx.spawn(async (cx) => {
      await Promise.all([this.loadMachines(), window()?.platform === "windows" && this.wsl.load()]);
      cx.notify();
    });
    this.machinePoll = cx.timer.every(3000, (cx) => {
      if (!this.machinePoll || !window()?.visible || this.herdBusy || Object.keys(this.machineBusy).length) {
        return;
      }
      cx.spawn(async (cx) => {
        await this.loadMachines();
        cx.notify();
      });
    });
  }

  leaveHerd() {
    this.machinePoll?.cancel();
    this.machinePoll = null;
    this.copyReset?.cancel();
    this.copyReset = null;
    this.copied = null;
  }

  cancelHerdEdit() {
    if (!this.machineEdit && !this.herdConfirm) {
      return false;
    }
    this.machineEdit = null;
    this.herdConfirm = null;
    return true;
  }

  copyHerdText(text: string, cx: Context) {
    cx.write_to_clipboard(text);
    this.copyReset?.cancel();
    this.copied = text;
    this.copyReset = cx.timer.after(1800, (cx) => {
      this.copied = null;
      cx.notify();
    });
    cx.notify();
  }

  openMachineAdd(tab?: string, herdSsh?: { name: string; target: string; existing: boolean }) {
    const { width } = globalThis.window.viewport_size();
    const zoom = settings().zoom;
    dismiss();
    openOverlay({
      mod: "machine-add",
      kind: "dialog",
      modal: true,
      width: Math.min(920, Math.max(1, width / zoom - 24)),
      props: { from: "settings", tab, herdSsh },
    });
  }

  loadMachines() {
    if (!this.machineLoad) {
      this.machineLoad = this.readMachines().finally(() => {
        this.machineLoad = null;
      });
    }
    return this.machineLoad;
  }

  async readMachines() {
    const herd = herdEnabled()
      ? hc(["--json", "network", "status"]).then(coreData).then(herdStatus).catch(herdFailure)
      : Promise.resolve(null);
    try {
      this.machineList = await listMachines(hc);
      this.machineError = null;
    } catch (error) {
      this.machineError = String(error);
    } finally {
      this.herd = await herd;
    }
  }

  async refreshMachines() {
    await this.machineLoad;
    await this.loadMachines();
  }

  machineKey(key: string, cx: Context) {
    const edit = this.machineEdit;
    if (!edit) {
      return;
    }
    if (!key || this.ui.keys.typing || this.machineBusy[edit.machine]) {
      return;
    }
    const field = this.ui.keys.field;
    if (key === "enter") {
      if (field === "cancel") {
        this.cancelMachineEdit(cx);
      } else if (field === "save" || (field === "name" && edit.action === "rename")) {
        this.machineAction(edit.machine, edit.action, cx, edit.name);
      }
      return;
    }
    const row = edit.action === "rename" ? ["name", "cancel", "save"] : ["cancel", "save"];
    this.ui.keys.move(neighbor([row], field, key), cx);
  }

  cancelMachineEdit(cx: Context) {
    this.machineEdit = null;
    this.ui.keys.move("section", cx);
  }

  machineAction(machine: string, action: string, cx: Context, name?: string) {
    if (this.machineBusy[machine]) {
      return;
    }
    const nextName = name?.trim() ?? "";
    if (action === "rename" && (!nextName || nextName === machine)) {
      return;
    }
    this.machineBusy[machine] = action;
    delete this.machineResults[machine];
    this.cancelMachineEdit(cx);
    cx.spawn(async (cx) => {
      try {
        const args = ["machine", action, machine];
        if (action === "rename") {
          args.push(nextName);
        }
        checkCore(await hc(args));
        this.machineNotice =
          action === "rename"
            ? `Renamed ${machine} to ${nextName}.`
            : `Removed ${machine}. Its terminals keep running there.`;
      } catch (error) {
        this.machineResults[machine] = { message: String(error), ok: false };
      } finally {
        await this.refreshMachines();
        delete this.machineBusy[machine];
        cx.notify();
      }
    });
  }

  machineRow(t: Theme, m: Machine) {
    const busy = this.machineBusy[m.name];
    const edit = this.machineEdit?.machine === m.name ? this.machineEdit : null;
    const state = String(m.state ?? "unknown").replaceAll(/[_-]/g, " ");
    const color = ["connected", "online"].includes(m.state)
      ? t.ansi2
      : ["connecting", "reconnecting"].includes(m.state)
        ? t.working
        : t.blocked;
    const result = this.machineResults[m.name];
    const members = herdEnabled() ? (this.herd?.members ?? []) : [];
    const shadow = m.shadows_network && members.find((member) => member.name === m.shadows_network);
    const controls = h_flex().max_w_full().flex_wrap().gap(6).items_center();
    if (busy) {
      controls.child(svg("mods/workspace-chrome/spinner.svg").size(12).text_color(t.working).spin(900)).child(
        div()
          .text_size(12)
          .text_color(t.muted)
          .child(busy === "rename" ? "Renaming…" : "Removing…"),
      );
    } else {
      if (shadow) {
        if (!this.herdBusy) {
          controls.child(
            this.ui.button(t, `st-switch-${m.name}`, "Switch to herd", (_e, cx) => {
              this.herdAction(["machine", "rm", "--ssh", m.name], cx, "ssh:" + m.name);
            }),
          );
        }
      } else if (herdEnabled() && this.herd?.admin && !members.some((member) => member.name === m.name)) {
        controls.child(
          this.ui.button(t, `st-add-herd-${m.name}`, "Add to herd", () =>
            this.openMachineAdd("invite", {
              name: m.name,
              target: m.target,
              existing: true,
            }),
          ),
        );
      }
      for (const [action, label] of [
        ["rename", "Rename"],
        ["rm", "Remove"],
      ]) {
        if (action === "rm" && (shadow || edit?.action === "rm")) {
          continue;
        }
        controls.child(
          this.ui.button(
            t,
            `st-m-${action}-${m.name}`,
            label,
            (_e, cx) => {
              this.machineEdit = { machine: m.name, action, name: m.name };
              if (action === "rename") {
                this.renameInput.set_value(m.name);
                this.renameInput.set_selected_range({
                  start: 0,
                  end: encodeURIComponent(m.name).replaceAll(/%[0-9A-F]{2}/g, "_").length,
                });
                this.ui.keys.field = "name";
                this.renameInput.focus();
                cx.notify();
              } else {
                this.ui.keys.move("cancel", cx);
              }
            },
            action === "rm" ? "danger" : "secondary",
          ),
        );
      }
    }
    const row = v_flex()
      .w_full()
      .min_h(54)
      .px(16)
      .py(12)
      .gap(8)
      .child(
        h_flex()
          .gap(12)
          .items_center()
          .flex_wrap()
          .child(this.ui.iconBox(t, "server"))
          .child(
            v_flex()
              .flex_grow(1)
              .flex_basis(130)
              .min_w(0)
              .gap(3)
              .child(
                h_flex()
                  .gap(6)
                  .items_center()
                  .child(div().text_size(13.5).font_medium().text_color(t.foreground).child(m.name))
                  .child(this.ui.pill(t, "SSH")),
              )
              .child(
                div()
                  .text_size(12)
                  .line_height("17px")
                  .text_color(t.muted)
                  .child(
                    `${m.target ?? ""}${shadow ? " · Also in your herd" : ""} · ${state} · ${m.version ? `hc ${m.version}` : "hc version unknown"}`,
                  ),
              ),
          )
          .when(m.keeps_running_after_logout === false, (el) =>
            el.child(
              div()
                .id(`st-m-logout-${m.name}`)
                .text_color(t.danger)
                .cursor_pointer()
                .tooltip("Agents stop when you disconnect. Click for the fix.")
                .map(this.ui.keys.control(`st-m-logout-${m.name}`, () => this.openMachineAdd("ssh")))
                .child("⚠"),
            ),
          )
          .child(controls.flex_none())
          .child(div().w(7).h(7).flex_none().rounded(4).bg(color)),
      );
    if (m.state === "needs_login") {
      const command = `hc machine login ${m.name}`;
      row.child(
        v_flex()
          .gap(5)
          .child(div().text_size(12.5).text_color(t.danger).child("needs a login: run"))
          .child(
            h_flex()
              .gap(8)
              .items_center()
              .child(div().flex_1().min_w(0).text_size(12.5).font_family(MONO).text_color(t.foreground).child(command))
              .child(
                this.ui.button(
                  t,
                  `st-m-login-copy-${m.name}`,
                  this.copied === command ? "Copied" : "Copy",
                  (_e, cx) => {
                    this.copyHerdText(command, cx);
                  },
                ),
              ),
          ),
      );
    }
    if (edit && !busy) {
      const cancelEdit = (_e: unknown, cx: Context) => this.cancelMachineEdit(cx);
      const field = this.ui.keys.field;
      if (edit.action === "rm") {
        row.child(
          this.ui.confirmStrip(
            t,
            `st-m-rm-${m.name}-strip`,
            `Remove ${m.name}? Its terminals keep running there.`,
            cancelEdit,
            (_e, cx) => this.machineAction(m.name, "rm", cx),
            field,
          ),
        );
      } else {
        row.child(
          v_flex()
            .gap(6)
            .child(div().text_size(12).text_color(t.dim).child("New name (addresses using the old name stop working)"))
            .child(
              h_flex()
                .gap(6)
                .items_center()
                .child(
                  div()
                    .flex_1()
                    .min_w(0)
                    .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
                    .child(
                      dialogBorder(
                        Input.new(this.renameInput)
                          .w_full()
                          .h(32)
                          .px(10)
                          .rounded(7)
                          .border_1()
                          .border_color(field === "name" ? t.accent : t.input)
                          .bg(t.rail)
                          .text_size(13)
                          .text_color(t.foreground),
                        this.ui.keys.typing,
                        field === "name",
                      ),
                    ),
                )
                .child(
                  this.ui
                    .button(t, `st-m-cancel-${m.name}`, "Cancel", cancelEdit)
                    .when(field === "cancel", dialogOutline),
                )
                .child(
                  this.ui
                    .button(t, `st-m-save-${m.name}`, "Save", (_e, cx) =>
                      this.machineAction(m.name, "rename", cx, edit.name),
                    )
                    .when(field === "save", dialogOutline),
                ),
            ),
        );
      }
    }
    if (result) {
      row.child(
        div()
          .text_size(12.5)
          .text_color(result.ok ? t.ansi2 : t.danger)
          .child(result.message),
      );
    }
    const error = this.herdErrors["ssh:" + m.name];
    if (error) {
      row.child(this.ui.notice(t, error));
    }
    return row;
  }

  machineHeaderAction(t: Theme) {
    if (!herdEnabled()) {
      return this.ui.primaryButton(t, "st-m-add", "+ Add a machine", () => this.openMachineAdd("ssh"));
    }
    const action = herdAddAction(this.herd);
    if (action === "setup") {
      return this.ui.primaryButton(t, "st-herd-setup", "Set up", () => this.openMachineAdd());
    }
    return this.ui.primaryButton(t, "st-herd-invite", "+ Add a machine", () =>
      this.openMachineAdd(action === "invite" ? undefined : "ssh"),
    );
  }

  herdStatus(t: Theme) {
    const status = this.herd;
    let title = "Reading herd status…";
    let subtitle = "";
    let color = t.dim;
    let cloud = false;
    let paused = false;
    if (status?.error) {
      const unavailable = unsupported(status.error.kind);
      title = unavailable ? "Update herdr-core" : "Herd status unavailable";
      subtitle = unavailable ? "Install the latest herdr-core to use Your herd." : status.error.message;
    } else if (status?.sync_state === "removed") {
      title = "Removed";
      subtitle = "This computer was removed from the herd and needs a new invite to rejoin.";
      color = t.blocked;
    } else if (status?.equivocated || status?.sync_state === "equivocated") {
      title = "Quarantined";
      subtitle = "Network conflict detected";
      color = t.blocked;
    } else if (status?.joined) {
      if (status.relay_state === "cut" || status.relay_state === "expired") {
        paused = true;
        title = "Relay access paused";
        color = t.working;
        cloud = true;
        subtitle = "Check your account to restore relay access.";
      } else if (status.sync_state === "kx_mismatch") {
        title = "Update needed";
        color = t.working;
        subtitle = "Update herdr-core to sync.";
      } else if (status.sync_state === "connected") {
        title = "Connected";
        color = t.ansi2;
        cloud = status.mode === "hosted";
        const relay = status.relays?.[0]?.replace(/^https?:\/\//, "").replace(/\/$/, "");
        subtitle = cloud ? "Herdr Cloud" : ["Self-hosted", relay].filter(Boolean).join(" · ");
      } else {
        title = "Offline";
        subtitle = "Reconnecting to herd…";
      }
    } else if (status?.joined === false) {
      title = "Set up your herd";
      subtitle = "Connect another computer or your phone.";
    }

    const subRow = h_flex()
      .gap(6)
      .items_center()
      .flex_wrap()
      .when(Boolean(subtitle), (el) => el.child(div().text_size(12).text_color(t.muted).child(subtitle)))
      .when(cloud, (el) =>
        el
          .when(Boolean(subtitle), (r) => r.child(div().text_size(12).text_color(t.dim).child("·")))
          .child(
            div()
              .id("st-herd-cloud")
              .text_size(12)
              .text_color(t.accent)
              .cursor_pointer()
              .hover((s) => s.opacity(0.8))
              .map(this.ui.keys.control("st-herd-cloud", (_e, cx) => cx.open_url("https://cloud.herdr.dev")))
              .child("cloud.herdr.dev ↗"),
          ),
      );
    return v_flex()
      .gap(5)
      .rounded(11)
      .border_1()
      .border_color(paused ? `${t.working}60` : t.subtleBorder)
      .bg(t.card)
      .child(
        h_flex()
          .w_full()
          .px(16)
          .py(14)
          .gap(12)
          .items_center()
          .justify_between()
          .child(
            h_flex()
              .gap(10)
              .items_center()
              .flex_1()
              .min_w(0)
              .child(div().size(8).flex_none().rounded_full().bg(color))
              .child(
                v_flex()
                  .gap(3)
                  .flex_1()
                  .min_w(0)
                  .child(div().text_size(13.5).font_semibold().text_color(t.foreground).child(title))
                  .child(subRow),
              ),
          ),
      )
      .when(status?.joined && !status.admin, (el) =>
        el.child(
          div()
            .px(16)
            .pb(12)
            .text_size(12)
            .text_color(t.muted)
            .child("Limited access · only herd admins can invite devices and manage access."),
        ),
      );
  }

  herdAction(args: Array<string>, cx: Context, key: string) {
    if (this.herdBusy) {
      return;
    }
    const errors = this.herdErrors;
    delete errors[key];
    this.herdBusy = true;
    cx.notify();
    cx.spawn(async (cx) => {
      try {
        await herdCommand(args);
        await this.refreshMachines();
        if (args[1] === "rm" && !args.includes("--ssh")) {
          this.navigation.removed(args[2], cx);
        }
      } catch (error) {
        errors[key] = coreIssue(error).message;
      } finally {
        this.herdBusy = false;
        cx.notify();
      }
    });
  }

  memberRow(t: Theme, member: Member, machines: Array<Machine>, device = false) {
    const machine = machines.find((m) => m.key === member.key || m.shadows_network === member.name);
    const online = ["connected", "online"].includes(machine?.state ?? "") || Boolean(device && member.core_id);
    const limited = member.outbound !== "everyone" || Boolean(member.expires_at);
    const status = member.blocked ? "Blocked" : online ? "Online" : "Offline";
    return h_flex()
      .id("st-device-" + member.key)
      .w_full()
      .min_h(44)
      .px(14)
      .py(9)
      .gap(10)
      .items_center()
      .cursor_pointer()
      .hover((s) => s.bg(t.rowHover))
      .map(
        this.ui.keys.control("st-device-" + member.key, (_e, cx) => {
          this.navigation.open(member, cx);
        }),
      )
      .child(this.ui.iconBox(t, device ? "smartphone" : "server"))
      .child(
        v_flex()
          .flex_1()
          .min_w(0)
          .gap(2)
          .child(
            h_flex()
              .gap(6)
              .items_center()
              .child(div().min_w(0).truncate().text_size(13).font_medium().text_color(t.foreground).child(member.name))
              .when(limited, (el) => el.child(this.ui.pill(t, "Limited", "warn"))),
          )
          .child(
            h_flex()
              .gap(6)
              .items_center()
              .flex_wrap()
              .text_size(11.5)
              .text_color(t.muted)
              .child(device ? accessLabel(member) : "Your herd")
              .when(Boolean(machine?.version), (el) =>
                el.child(
                  div()
                    .font_family(MONO)
                    .child("· hc " + machine?.version),
                ),
              ),
          ),
      )
      .child(
        h_flex()
          .flex_none()
          .items_center()
          .gap(8)
          .child(
            div()
              .size(7)
              .rounded_full()
              .bg(member.blocked ? t.blocked : online ? t.ansi2 : t.dim),
          )
          .child(div().text_size(11.5).text_color(t.dim).child(status))
          .child(svg("mods/workspace-chrome/chevron-right.svg").size(14).text_color(t.dim)),
      );
  }

  deviceDetail(t: Theme, member: Member) {
    const { admin: isAdmin, members = [] } = this.herd ?? {};
    const machines = members.filter((m) => !m.blocked && m.inbound !== "nobody");
    const all = member.outbound === "everyone";
    const limited = !all || Boolean(member.expires_at);
    const scope = new Set((member.outbound ?? "").split(","));
    const selected = (machine: Member) => all || scope.has(machine.name) || scope.has(machine.key);
    const canChange = isAdmin && !this.herdBusy;
    const lastAdmin = member.admin && members.filter((m) => m.admin && !m.expires_at).length <= 1;
    const key = member.fingerprint ?? member.key;
    const adminKey = "admin:" + member.key;
    const scopeKey = "scope:" + member.key;
    const expiryKey = "expiry:" + member.key;
    const access = (key: string, args: Array<string>, cx: Context) =>
      this.herdAction(["machine", "access", member.key, ...args], cx, key);
    const error = (key: string) => this.herdErrors[key] ?? "";
    const admin = this.ui.toggle(
      t,
      "st-device-admin",
      member.admin,
      canChange && !lastAdmin && !limited
        ? (_e, cx) => access(adminKey, ["--admin", member.admin ? "off" : "on"], cx)
        : undefined,
    );
    const accessRows = [
      this.ui.row(
        t,
        limited ? "Limited access" : "Full access",
        limited ? "Access can be limited by machine or expiry." : "Every machine, no end",
        div(),
      ),
      this.ui.row(
        t,
        "Manage the herd",
        lastAdmin ? "At least one admin is required." : limited ? "Admins need full access with no expiry." : "",
        admin,
      ),
    ];
    if (error(adminKey)) {
      accessRows.push(
        div()
          .px(16)
          .py(8)
          .child(this.ui.notice(t, error(adminKey))),
      );
    }
    if (machines.length) {
      const editable = isAdmin && !member.admin;
      accessRows.push(
        v_flex()
          .gap(6)
          .px(16)
          .py(12)
          .child(div().text_size(12).font_medium().text_color(t.muted).child("Can reach these machines"))
          .when(!editable, (el) =>
            el.child(
              div()
                .text_size(12)
                .text_color(t.dim)
                .child(
                  machines
                    .filter(selected)
                    .map((machine) => machine.name)
                    .join(", ") || "None",
                ),
            ),
          )
          .when(editable, (el) =>
            el.child(
              v_flex().children(
                machines.map((machine) => {
                  const on = selected(machine);
                  return h_flex()
                    .id("st-device-scope-" + machine.key)
                    .gap(9)
                    .items_center()
                    .px(8)
                    .py(5)
                    .rounded(6)
                    .text_size(12.5)
                    .text_color(t.foreground)
                    .when(canChange, (row) =>
                      row
                        .cursor_pointer()
                        .hover((s) => s.bg(t.rowHover))
                        .map(
                          this.ui.keys.control("st-device-scope-" + machine.key, (_e, cx) => {
                            const keys = machines
                              .filter((other) => (other.key === machine.key ? !on : selected(other)))
                              .map((other) => other.key);
                            const outbound = keys.length === machines.length ? "everyone" : keys.join(",") || "off";
                            access(scopeKey, ["--outbound", outbound], cx);
                          }),
                        ),
                    )
                    .child(
                      div()
                        .size(16)
                        .flex_none()
                        .rounded(4)
                        .flex()
                        .justify_center()
                        .items_center()
                        .bg(on ? t.accent : t.control)
                        .border_1()
                        .border_color(on ? t.accent : t.border)
                        .when(on, (box) =>
                          box.child(svg("mods/workspace-chrome/check.svg").size(11).text_color(t.accent_foreground)),
                        ),
                    )
                    .child(machine.name);
                }),
              ),
            ),
          )
          .when(Boolean(error(scopeKey)), (el) => el.child(this.ui.notice(t, error(scopeKey)))),
      );
    }
    const expires = member.expires_at;
    if (expires) {
      const days = Math.max(0, Math.ceil((expires - Date.now() / 1000) / 86_400));
      const expiry = isAdmin
        ? h_flex()
            .gap(6)
            .flex_wrap()
            .child(
              this.ui.button(
                t,
                "st-device-extend",
                "Extend +7d",
                canChange
                  ? (_e, cx) => {
                      const seconds = Math.max(0, Math.ceil(expires - Date.now() / 1000)) + 604_800;
                      access(expiryKey, ["--extend", seconds + "s"], cx);
                    }
                  : undefined,
              ),
            )
            .child(
              this.ui.button(
                t,
                "st-device-no-expiry",
                "Remove expiry",
                canChange ? (_e, cx) => access(expiryKey, ["--no-expiry"], cx) : undefined,
              ),
            )
        : div();
      accessRows.push(
        this.ui.row(
          t,
          days ? "Access ends in " + days + (days === 1 ? " day" : " days") : "Access expired",
          "",
          expiry,
        ),
      );
      if (error(expiryKey)) {
        accessRows.push(
          div()
            .px(16)
            .py(8)
            .child(this.ui.notice(t, error(expiryKey))),
        );
      }
    }
    return v_flex()
      .gap(20)
      .child(this.ui.group(t, "Access", accessRows))
      .child(
        this.ui.group(t, "Key", [
          this.ui.row(
            t,
            "Fingerprint",
            null,
            h_flex()
              .gap(8)
              .flex_wrap()
              .items_center()
              .child(div().text_size(12).max_w_full().min_w(0).font_family(MONO).text_color(t.muted).child(key))
              .child(
                this.ui.button(t, "st-device-copy", this.copied === key ? "Copied" : "Copy", (_e, cx) =>
                  this.copyHerdText(key, cx),
                ),
              ),
          ),
        ]),
      )
      .when(isAdmin, (el) =>
        el.child(
          this.herdDanger(
            t,
            "Remove from herd",
            "Remove " + member.name + "? This device will need a new invite to rejoin.",
            ["machine", "rm", member.key],
          ),
        ),
      );
  }

  herdDanger(t: Theme, title: string, about: string, args: Array<string>) {
    const key = "danger:" + args.join(":");
    const confirming = this.herdConfirm === key;
    const error = this.herdErrors[key];
    const controls = confirming
      ? this.ui.confirmStrip(
          t,
          "st-herd-confirm",
          null,
          (_e, cx) => {
            this.herdConfirm = null;
            cx.notify();
          },
          (_e, cx) => {
            if (this.herdConfirm !== key) {
              return;
            }
            this.herdConfirm = null;
            this.herdAction(args, cx, key);
          },
        )
      : this.ui.button(
          t,
          "st-herd-danger",
          title,
          this.herdBusy
            ? undefined
            : (_e, cx) => {
                this.herdConfirm = key;
                cx.notify();
              },
          "danger",
        );
    return this.ui.card(t, [
      this.ui.row(t, title, about, controls),
      ...(error ? [div().px(14).py(8).child(this.ui.notice(t, error))] : []),
    ]);
  }

  machines(t: Theme) {
    const activeWsl = settings()?.wsl ?? null;
    const selectedWsl = this.ui.store.wsl;
    const hasWsl =
      window()?.platform === "windows" && (this.wsl.distros.length > 0 || Boolean(selectedWsl) || Boolean(activeWsl));
    const local = machines().find((m) => m.name === null);
    const connected = local?.layout === "ready";
    const state = connected ? "Connected" : local?.layout === "loading" ? "Connecting…" : "Unavailable";
    const pendingRestart = hasWsl && selectedWsl !== activeWsl;
    const localAbout = [
      activeWsl && `WSL (${activeWsl})`,
      state,
      pendingRestart && `Restart to switch to ${selectedWsl ?? "Windows"}`,
    ]
      .filter(Boolean)
      .join(" · ");
    const statusDot = div()
      .w(7)
      .h(7)
      .rounded(4)
      .bg(connected ? t.ansi2 : t.dim);
    const localControl = hasWsl
      ? h_flex()
          .gap(8)
          .items_center()
          .child(this.wsl.button(t))
          .when(pendingRestart, (el) =>
            el.child(this.ui.button(t, "st-wsl-restart", "Restart", () => run("app.restart"))),
          )
          .when(connected, (el) => el.child(statusDot))
      : statusDot;
    const allMachines = this.machineList ?? [];
    const remote = allMachines.filter((m) => !m.temporary && (herdEnabled() || !m.network));
    if (!herdEnabled()) {
      const plainRows = [
        this.ui.row(t, "This computer", localAbout, localControl).id("st-local-machine"),
        ...((hasWsl && this.wsl.error) || this.ui.store.errors.wsl
          ? [this.ui.row(t, "WSL", this.wsl.error, div(), "wsl")]
          : []),
        ...remote.map((m) => this.machineRow(t, m)),
      ];
      const needsFooter = !this.machineList || remote.length === 0 || this.machineError || this.machineNotice;
      const plainFooter = v_flex()
        .w_full()
        .min_h(52)
        .px(16)
        .py(12)
        .gap(8)
        .justify_center()
        .when(this.machineList === null && !this.machineError, (el) =>
          el.child(
            h_flex()
              .gap(8)
              .items_center()
              .child(svg("mods/workspace-chrome/spinner.svg").size(12).text_color(t.working).spin(900))
              .child(div().text_size(12).text_color(t.muted).child("Reading machines…")),
          ),
        )
        .when(this.machineList && remote.length === 0, (el) =>
          el.child(div().text_size(12).text_color(t.muted).child("No other machines yet.")),
        )
        .when(Boolean(this.machineError), (el) =>
          el.child(
            div()
              .text_size(12)
              .text_color(t.danger)
              .child(this.machineError ?? ""),
          ),
        )
        .when(Boolean(this.machineNotice), (el) =>
          el.child(
            div()
              .text_size(12)
              .text_color(t.ansi2)
              .child(this.machineNotice ?? ""),
          ),
        );
      return this.ui.group(t, "Machines", needsFooter ? [...plainRows, plainFooter] : plainRows);
    }
    const members = this.herd?.members ?? [];
    const hidden = new Set(allMachines.filter((m) => m.temporary).map((m) => m.key));
    const ssh = remote.filter((m) => !m.network);
    const localRow = h_flex()
      .id("st-local-machine")
      .w_full()
      .min_h(44)
      .px(14)
      .py(9)
      .gap(10)
      .items_center()
      .child(this.ui.iconBox(t, "monitor"))
      .child(
        v_flex()
          .flex_1()
          .min_w(0)
          .gap(2)
          .child(
            h_flex()
              .gap(6)
              .items_center()
              .child(
                div()
                  .text_size(13)
                  .font_medium()
                  .text_color(t.foreground)
                  .child(this.herd?.own_name ?? "This computer"),
              )
              .when(Boolean(this.herd?.own_name), (el) => el.child(this.ui.pill(t, "This computer"))),
          )
          .child(h_flex().gap(6).items_center().flex_wrap().text_size(11.5).text_color(t.muted).child(localAbout)),
      )
      .child(div().flex_none().child(localControl));
    const rows = [
      localRow,
      ...((hasWsl && this.wsl.error) || this.ui.store.errors.wsl
        ? [this.ui.row(t, "WSL", this.wsl.error, div(), "wsl")]
        : []),
      ...remote
        .filter((m) => m.network && !members.some((member) => member.key === m.key))
        .map((m) => this.ui.row(t, m.name, "Your herd", div())),
      ...members
        .filter(
          (m) =>
            !m.is_self &&
            m.inbound !== "nobody" &&
            !m.blocked &&
            !hidden.has(m.key) &&
            !ssh.some((s) => s.shadows_network === m.name),
        )
        .map((m) => this.memberRow(t, m, remote)),
      ...ssh.map((m) => this.machineRow(t, m)),
    ];
    const showFooter =
      (this.machineList === null && !this.machineError) ||
      (this.machineList && remote.length === 0) ||
      Boolean(this.machineError) ||
      Boolean(this.machineNotice);
    const footer = showFooter
      ? [
          v_flex()
            .w_full()
            .min_h(44)
            .px(16)
            .py(10)
            .gap(6)
            .justify_center()
            .when(this.machineList === null && !this.machineError, (el) =>
              el.child(
                h_flex()
                  .gap(8)
                  .items_center()
                  .child(svg("mods/workspace-chrome/spinner.svg").size(12).text_color(t.working).spin(900))
                  .child(div().text_size(12).text_color(t.muted).child("Reading machines…")),
              ),
            )
            .when(this.machineList && remote.length === 0, (el) =>
              el.child(div().text_size(12).text_color(t.muted).child("No other machines yet.")),
            )
            .when(Boolean(this.machineError), (el) =>
              el.child(
                div()
                  .text_size(12)
                  .text_color(t.danger)
                  .child(this.machineError ?? ""),
              ),
            )
            .when(Boolean(this.machineNotice), (el) =>
              el.child(
                div()
                  .text_size(12)
                  .text_color(t.ansi2)
                  .child(this.machineNotice ?? ""),
              ),
            ),
        ]
      : [];
    const devices = members.filter((m) => !m.is_self && m.inbound === "nobody");
    return v_flex()
      .gap(20)
      .child(this.herdStatus(t))
      .child(this.ui.group(t, "Machines", [...rows, ...footer], null, "Shown in your sidebar"))
      .when(devices.length > 0, (el) =>
        el.child(
          this.ui.group(
            t,
            "Other devices",
            devices.map((m) => this.memberRow(t, m, allMachines, true)),
            null,
            "Not shown in sidebar",
          ),
        ),
      )
      .when(this.herd?.joined, (el) =>
        el.child(
          this.herdDanger(
            t,
            "Leave this herd",
            "This computer will lose access to your herd and need a new invite to rejoin.",
            ["network", "leave"],
          ),
        ),
      );
  }
}
