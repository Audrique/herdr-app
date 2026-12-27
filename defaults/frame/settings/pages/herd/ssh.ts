import type { Theme } from "../../../../frontend.js";
import type { Devices } from "./devices.js";
import { div, svg } from "gpui-kit";
import { h_flex, v_flex, Input } from "gpui-base";
import type { Context } from "gpui-kit";
import { dialogBorder, dialogOutline } from "../../shared/input/dialog-keys.js";
import { MONO } from "../../ui.js";
import type { SshEntry } from "./inventory.js";
import { sameEntry } from "./inventory.js";

export function sshRow(devices: Devices, t: Theme, entry: SshEntry) {
  const { ui } = devices;
  const { machine: m, shadow, canInvite } = entry;
  const busy = devices.machineBusy.get(m.name);
  const current = devices.machineEdit;
  const edit = current && sameEntry(current.entry, entry) ? current : null;
  const state = String(m.state ?? "unknown").replaceAll(/[_-]/g, " ");
  const color = ["connected", "online"].includes(m.state)
    ? t.ansi2
    : ["connecting", "reconnecting"].includes(m.state)
      ? t.working
      : t.blocked;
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
      if (!devices.herdBusy) {
        controls.child(
          ui.button(t, `st-switch-${m.name}`, "Switch to herd", (_e, cx) => {
            if (devices.current(entry)?.shadow) {
              devices.herdAction(["machine", "rm", "--ssh", m.name], cx, "ssh:" + m.name);
            }
          }),
        );
      }
    } else if (canInvite) {
      controls.child(
        ui.button(
          t,
          `st-add-herd-${m.name}`,
          "Add to herd",
          () =>
            devices.current(entry)?.canInvite &&
            devices.openMachineAdd("invite", {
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
    ] as const) {
      if (action === "rm" && (shadow || edit?.action === "rm")) {
        continue;
      }
      controls.child(
        ui.button(
          t,
          `st-m-${action}-${m.name}`,
          label,
          (_e, cx) => devices.begin(entry, action, cx),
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
        .child(ui.iconBox(t, "server"))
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
                .child(ui.pill(t, "SSH")),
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
              .map(ui.keys.control(`st-m-logout-${m.name}`, () => devices.openMachineAdd("ssh")))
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
              ui.button(t, `st-m-login-copy-${m.name}`, devices.copied === command ? "Copied" : "Copy", (_e, cx) => {
                devices.copy(command, cx);
              }),
            ),
        ),
    );
  }
  if (edit && !busy) {
    const cancelEdit = (_e: unknown, cx: Context) => devices.cancel(edit, cx);
    const field = ui.keys.field;
    if (edit.action === "rm") {
      row.child(
        ui.confirmStrip(
          t,
          `st-m-rm-${m.name}-strip`,
          `Remove ${m.name}? Its terminals keep running there.`,
          cancelEdit,
          (_e, cx) => devices.save(edit, cx),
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
                      Input.new(devices.renameInput)
                        .w_full()
                        .h(32)
                        .px(10)
                        .rounded(7)
                        .border_1()
                        .border_color(field === "name" ? t.accent : t.input)
                        .bg(t.rail)
                        .text_size(13)
                        .text_color(t.foreground),
                      ui.keys.typing,
                      field === "name",
                    ),
                  ),
              )
              .child(
                devices.ui
                  .button(t, `st-m-cancel-${m.name}`, "Cancel", cancelEdit)
                  .when(field === "cancel", dialogOutline),
              )
              .child(
                devices.ui
                  .button(t, `st-m-save-${m.name}`, "Save", (_e, cx) => devices.save(edit, cx))
                  .when(field === "save", dialogOutline),
              ),
          ),
      );
    }
  }
  const error = devices.errors.get("ssh:" + m.name);
  if (error) {
    row.child(ui.notice(t, error));
  }
  return row;
}
