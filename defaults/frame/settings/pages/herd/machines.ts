import type { Element } from "gpui-kit";
import type { Theme } from "../../../../frontend.js";
import type { Devices } from "./devices.js";
import type { Member, Machine } from "../../../../types/settings.js";
import { div, svg } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { run, machines, settings, window } from "herdr";
import { accessLabel } from "../../shared/desktop/machines.js";
import { herdEnabled } from "../../shared/desktop/host-options.js";
import { MONO } from "../../ui.js";
import { herdStatus } from "./status.js";
import { herdDanger } from "./access.js";
import { sshRow } from "./ssh.js";

interface Identity {
  icon: string;
  name: string;
  badge?: Element;
  about: string;
  version?: string;
}

function deviceRow({ ui }: Devices, t: Theme, { icon, name, badge, about, version }: Identity) {
  const title = h_flex()
    .gap(6)
    .items_center()
    .child(div().min_w(0).truncate().text_size(13).font_medium().text_color(t.foreground).child(name));
  if (badge) {
    title.child(badge);
  }
  const description = h_flex().gap(6).items_center().flex_wrap().text_size(11.5).text_color(t.muted).child(about);
  if (version) {
    description.child(
      div()
        .font_family(MONO)
        .child("· hc " + version),
    );
  }
  return h_flex()
    .w_full()
    .min_h(44)
    .px(14)
    .py(9)
    .gap(10)
    .items_center()
    .child(ui.iconBox(t, icon))
    .child(v_flex().flex_1().min_w(0).gap(2).child(title).child(description));
}

function memberRow(devices: Devices, t: Theme, member: Member, machines: Array<Machine>, device = false) {
  const { ui } = devices;
  const machine = machines.find((m) => m.key === member.key || m.shadows_network === member.name);
  const online = ["connected", "online"].includes(machine?.state ?? "") || Boolean(device && member.core_id);
  const limited = member.outbound !== "everyone" || Boolean(member.expires_at);
  const status = member.blocked ? "Blocked" : online ? "Online" : "Offline";
  const id = "st-device-" + member.key;
  return deviceRow(devices, t, {
    icon: device ? "smartphone" : "server",
    name: member.name,
    badge: limited ? ui.pill(t, "Limited", "warn") : undefined,
    about: device ? accessLabel(member) : "Your herd",
    version: machine?.version,
  })
    .id(id)
    .cursor_pointer()
    .hover((s) => s.bg(t.rowHover))
    .map(ui.keys.control(id, (_e, cx) => devices.navigation.open(member, cx)))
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

export function machineList(devices: Devices, t: Theme) {
  const { ui } = devices;
  const activeWsl = settings()?.wsl ?? null;
  const selectedWsl = ui.store.wsl;
  const hasWsl =
    window()?.platform === "windows" && (devices.wsl.distros.length > 0 || Boolean(selectedWsl) || Boolean(activeWsl));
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
        .child(devices.wsl.button(t))
        .when(pendingRestart, (el) => el.child(ui.button(t, "st-wsl-restart", "Restart", () => run("app.restart"))))
        .when(connected, (el) => el.child(statusDot))
    : statusDot;
  const herd = herdEnabled();
  const { visible, ssh, unmatched, peers, devices: others } = devices.inventory;
  const wslRows =
    (hasWsl && devices.wsl.error) || ui.store.errors.wsl ? [ui.row(t, "WSL", devices.wsl.error, div(), "wsl")] : [];
  const localRow = herd
    ? deviceRow(devices, t, {
        icon: "monitor",
        name: devices.herd?.own_name ?? "This computer",
        badge: devices.herd?.own_name ? ui.pill(t, "This computer") : undefined,
        about: localAbout,
      }).child(div().flex_none().child(localControl))
    : ui.row(t, "This computer", localAbout, localControl);
  const remoteRows = [
    ...unmatched.map((m) => ui.row(t, m.name, "Your herd", div())),
    ...peers.map((member) => memberRow(devices, t, member, visible)),
    ...ssh.map((entry) => sshRow(devices, t, entry)),
  ];
  const rows = [localRow.id("st-local-machine"), ...wslRows, ...remoteRows];
  const { machineError, machineNotice } = devices;
  const loading = devices.machineList === null && !machineError;
  if (loading || !remoteRows.length || machineError || machineNotice) {
    const footer = v_flex()
      .w_full()
      .min_h(herd ? 44 : 52)
      .px(16)
      .py(herd ? 10 : 12)
      .gap(herd ? 6 : 8)
      .justify_center();
    if (machineError) {
      footer.child(div().text_size(12).text_color(t.danger).child(machineError));
    } else if (loading) {
      footer.child(
        h_flex()
          .gap(8)
          .items_center()
          .child(svg("mods/workspace-chrome/spinner.svg").size(12).text_color(t.working).spin(900))
          .child(div().text_size(12).text_color(t.muted).child("Reading machines…")),
      );
    } else if (!remoteRows.length) {
      footer.child(div().text_size(12).text_color(t.muted).child("No other machines yet."));
    }
    if (machineNotice) {
      footer.child(div().text_size(12).text_color(t.ansi2).child(machineNotice));
    }
    rows.push(footer);
  }
  if (!herd) {
    return ui.group(t, "Machines", rows);
  }
  return v_flex()
    .gap(20)
    .child(herdStatus(devices, t))
    .child(ui.group(t, "Machines", rows, null, "Shown in your sidebar"))
    .when(others.length > 0, (el) =>
      el.child(
        ui.group(
          t,
          "Other devices",
          others.map((m) => memberRow(devices, t, m, devices.machineList ?? [], true)),
          null,
          "Not shown in sidebar",
        ),
      ),
    )
    .when(devices.herd?.joined, (el) => el.child(herdDanger(devices, t, "leave")));
}
