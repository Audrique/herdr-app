import type { Theme } from "../../../../frontend.js";
import type { Devices } from "./devices.js";
import type { Member } from "../../../../types/settings.js";
import type { Context } from "gpui-kit";
import { div, svg } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { MONO } from "../../ui.js";

export function deviceDetail(devices: Devices, t: Theme, member: Member) {
  const { ui } = devices;
  const { admin: isAdmin, members = [] } = devices.herd ?? {};
  const machines = members.filter((m) => !m.blocked && m.inbound !== "nobody");
  const all = member.outbound === "everyone";
  const limited = !all || Boolean(member.expires_at);
  const scope = new Set((member.outbound ?? "").split(","));
  const selected = (machine: Member) => all || scope.has(machine.name) || scope.has(machine.key);
  const canChange = isAdmin && !devices.herdBusy;
  const lastAdmin = member.admin && members.filter((m) => m.admin && !m.expires_at).length <= 1;
  const key = member.fingerprint ?? member.key;
  const adminKey = "admin:" + member.key;
  const scopeKey = "scope:" + member.key;
  const expiryKey = "expiry:" + member.key;
  const access = (key: string, args: Array<string>, cx: Context) =>
    devices.herdAction(["machine", "access", member.key, ...args], cx, key);
  const error = (key: string) => devices.errors.get(key) ?? "";
  const admin = ui.toggle(
    t,
    "st-device-admin",
    member.admin,
    canChange && !lastAdmin && !limited
      ? (_e, cx) => access(adminKey, ["--admin", member.admin ? "off" : "on"], cx)
      : undefined,
  );
  const accessRows = [
    ui.row(
      t,
      limited ? "Limited access" : "Full access",
      limited ? "Access can be limited by machine or expiry." : "Every machine, no end",
      div(),
    ),
    ui.row(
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
        .child(ui.notice(t, error(adminKey))),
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
                        ui.keys.control("st-device-scope-" + machine.key, (_e, cx) => {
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
        .when(Boolean(error(scopeKey)), (el) => el.child(ui.notice(t, error(scopeKey)))),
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
            ui.button(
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
            ui.button(
              t,
              "st-device-no-expiry",
              "Remove expiry",
              canChange ? (_e, cx) => access(expiryKey, ["--no-expiry"], cx) : undefined,
            ),
          )
      : div();
    accessRows.push(
      ui.row(t, days ? "Access ends in " + days + (days === 1 ? " day" : " days") : "Access expired", "", expiry),
    );
    if (error(expiryKey)) {
      accessRows.push(
        div()
          .px(16)
          .py(8)
          .child(ui.notice(t, error(expiryKey))),
      );
    }
  }
  return v_flex()
    .gap(20)
    .child(ui.group(t, "Access", accessRows))
    .child(
      ui.group(t, "Key", [
        ui.row(
          t,
          "Fingerprint",
          null,
          h_flex()
            .gap(8)
            .flex_wrap()
            .items_center()
            .child(div().text_size(12).max_w_full().min_w(0).font_family(MONO).text_color(t.muted).child(key))
            .child(
              ui.button(t, "st-device-copy", devices.copied === key ? "Copied" : "Copy", (_e, cx) =>
                devices.copy(key, cx),
              ),
            ),
        ),
      ]),
    )
    .when(isAdmin, (el) => el.child(herdDanger(devices, t, member)));
}

export function herdDanger(devices: Devices, t: Theme, target: "leave" | Member) {
  const title = target === "leave" ? "Leave this herd" : "Remove from herd";
  const about =
    target === "leave"
      ? "This computer will lose access to your herd and need a new invite to rejoin."
      : "Remove " + target.name + "? This device will need a new invite to rejoin.";
  const args = target === "leave" ? ["network", "leave"] : ["machine", "rm", target.key];
  const { ui } = devices;
  const key = "danger:" + args.join(":");
  const edit = devices.edit;
  const confirming = edit?.action === "confirm" && edit.key === key;
  const error = devices.errors.get(key);
  const controls = confirming
    ? ui.confirmStrip(
        t,
        "st-herd-confirm",
        null,
        (_e, cx) => {
          if (devices.cancelEdit(edit)) {
            cx.notify();
          }
        },
        (_e, cx) => {
          if (!devices.cancelEdit(edit)) {
            return;
          }
          if (
            target === "leave"
              ? devices.herd?.joined
              : devices.herd?.admin && devices.herd.members?.some((m) => m.key === target.key)
          ) {
            devices.herdAction(args, cx, key, target === "leave" ? undefined : target.key);
          } else {
            cx.notify();
          }
        },
      )
    : ui.button(
        t,
        "st-herd-danger",
        title,
        devices.herdBusy ? undefined : (_e, cx) => devices.confirm(key, cx),
        "danger",
      );
  return ui.card(t, [
    ui.row(t, title, about, controls),
    ...(error ? [div().px(14).py(8).child(ui.notice(t, error))] : []),
  ]);
}
