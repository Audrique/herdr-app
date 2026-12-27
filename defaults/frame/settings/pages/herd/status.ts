import type { Theme } from "../../../../frontend.js";
import type { Devices } from "./devices.js";
import { div } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { herdEnabled } from "../../shared/desktop/host-options.js";
import { unsupported } from "../../shared/desktop/machines.js";
import { herdAddAction } from "./inventory.js";

export function machineHeaderAction(devices: Devices, t: Theme) {
  const { ui } = devices;
  if (!herdEnabled()) {
    return ui.primaryButton(t, "st-m-add", "+ Add a machine", () => devices.openMachineAdd("ssh"));
  }
  const action = herdAddAction(devices.herd);
  if (action === "setup") {
    return ui.primaryButton(t, "st-herd-setup", "Set up", () => devices.openMachineAdd());
  }
  return ui.primaryButton(t, "st-herd-invite", "+ Add a machine", () =>
    devices.openMachineAdd(action === "invite" ? undefined : "ssh"),
  );
}

export function herdStatus(devices: Devices, t: Theme) {
  const { ui } = devices;
  const status = devices.herd;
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
            .map(ui.keys.control("st-herd-cloud", (_e, cx) => cx.open_url("https://cloud.herdr.dev")))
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
        .gap(10)
        .items_center()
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
