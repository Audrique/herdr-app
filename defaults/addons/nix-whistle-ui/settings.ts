// The settings dialog: draws whistle's config (shared("whistle.config"),
// docs/contracts/config.md) and nothing else: the config problems, the mapping conflicts (each
// with "Keep <mod>'s"), the keys mapped over mods', and the layout's mods that offer mappings,
// each with an on/off switch. The buttons run whistle's settings commands (ui.js builds them);
// whistle writes whistle.json and publishes the config again, which this redraws.

import type { Element, Color } from "gpui-kit";
import type { ScrollHandle } from "gpui-base";
import type { Theme, Click } from "../../frontend.js";
import type { PublicConfig } from "../../types/whistle.js";
import type { DialogKeys } from "./shared/input/dialog-keys.js";
import { dialogHints, dialogOutline } from "./shared/input/dialog-keys.js";
import { neighbor } from "./shared/input/selection.js";
import { div } from "gpui-kit";
import { h_flex, v_flex } from "gpui-base";
import { mappingsCommand, keepCommand } from "./ui.js";

const toggle = (t: Theme, id: string, on: boolean, onClick: Click) =>
  div()
    .id(id)
    .w(36)
    .h(20)
    .p(2)
    .cursor_pointer()
    .bg(on ? t.accent : t.hover)
    .flex()
    .when(on, (el) => el.justify_end())
    .on_click(onClick)
    .child(
      div()
        .w(16)
        .h(16)
        .bg(on ? t.accent_foreground : t.muted),
    );

const button = (t: Theme, id: string, text: string, onClick: Click) =>
  div()
    .id(id)
    .px(8)
    .h(22)
    .flex()
    .items_center()
    .cursor_pointer()
    .border_1()
    .border_color(t.border)
    .bg(t.background)
    .hover((s) => s.border_color(t.accent))
    .text_size(11.5)
    .text_color(t.foreground)
    .on_click(onClick)
    .child(text);

const heading = (t: Theme, s: string) =>
  div().pt(12).pb(4).flex_none().text_size(11).font_semibold().text_color(t.dim).child(s);
const line = (t: Theme, id: string, text: string, color?: Color) =>
  h_flex()
    .id(id)
    .min_h(26)
    .flex_none()
    .px(6)
    .gap(10)
    .items_center()
    .hover((s) => s.bg(t.hover))
    .child(
      div()
        .flex_1()
        .min_w(0)
        .text_size(12.5)
        .line_height("17px")
        .text_color(color ?? t.muted)
        .child(text),
    );

// vm: whistle's config (read.js configOf), or null (whistle hasn't published it); t: theme();
// run(command): runs a whistle command.
export function renderSettings(
  vm: PublicConfig | null,
  t: Theme,
  run: (command: string) => void,
  keys: DialogKeys<string | null>,
  scroll: ScrollHandle,
) {
  const top = h_flex()
    .gap(10)
    .items_center()
    .pb(6)
    .child(div().text_size(15).font_semibold().child("Whistle"))
    .child(div().flex_1())
    .child(
      div()
        .text_size(11)
        .text_color(t.dim)
        .child(dialogHints(["cancel", "Close"])),
    );
  const root = v_flex()
    .id("whistle-ui-settings")
    .size_full()
    .min_h(0)
    .p(18)
    .gap(6)
    .bg(t.chrome)
    .text_color(t.foreground)
    .child(top);
  if (!vm) {
    return keys.frame(
      root.child(div().text_size(12.5).text_color(t.dim).child("Whistle isn't running, so there is nothing to show.")),
      { fill: true, label: [["cancel", "Close"]] },
    );
  }
  const { problems = [], conflicts = [], overrides = [], mods = [] } = vm;
  const rows = [heading(t, `PROBLEMS · ${problems.length}`)];
  if (!problems.length) {
    rows.push(line(t, "wu-p-none", "None: whistle runs on all of its config."));
  }
  problems.forEach((p, i) => rows.push(line(t, `wu-p-${i}`, `${p.source}: ${p.detail}`, t.blocked)));
  const actions = new Map<string, { action: () => void; row: number; el: Element }>();
  const controls: Array<Array<string>> = [];
  const selectable = (el: Element, id: string, action: () => void) => {
    actions.set(id, { action, row: rows.length, el });
    return el;
  };
  if (conflicts.length) {
    rows.push(heading(t, `MAPPING CONFLICTS · ${conflicts.length}`));
    conflicts.forEach((c, i) => {
      const row: Array<string> = [];
      controls.push(row);
      rows.push(
        line(t, `wu-c-${i}`, `${c.text}: neither counts until you settle it`, t.blocked).children(
          (c.keep ?? []).map((k) => {
            const id = keepCommand(k.mod, c.seq);
            row.push(id);
            return selectable(
              button(t, id, `Keep ${k.mod}'s`, () => run(id)),
              id,
              () => run(id),
            );
          }),
        ),
      );
    });
  }
  if (overrides.length) {
    rows.push(heading(t, `OVER MODS' KEYS · ${overrides.length}`));
    overrides.forEach((o, i) => rows.push(line(t, `wu-o-${i}`, o.text)));
  }
  rows.push(heading(t, `MODS' MAPPINGS · ${mods.length}`));
  if (!mods.length) {
    rows.push(line(t, "wu-m-none", "No mod in this layout offers mappings."));
  }
  mods.forEach((m, i) => {
    const action = () => run(mappingsCommand(m.name, !m.on));
    controls.push([m.name]);
    rows.push(
      line(t, `wu-m-${i}`, m.name, t.foreground).child(
        selectable(toggle(t, `wu-m-${i}-on`, m.on, action), m.name, action),
      ),
    );
    (m.problems ?? []).forEach((p, j) => rows.push(line(t, `wu-m-${i}-p-${j}`, p, t.blocked).pl(24)));
  });
  if (keys.field === null || !actions.has(keys.field)) {
    keys.field = actions.keys().next().value ?? null;
  }
  const selected = keys.field === null ? undefined : actions.get(keys.field);
  dialogOutline(selected?.el ?? root);
  const rowsWithControls = controls.filter((row) => row.length);
  const body = keys
    .bind(root, (key, cx) => {
      if (!key || keys.field === null) {
        return;
      }
      if (key === "enter") {
        return actions.get(keys.field)?.action();
      }
      const next = neighbor(rowsWithControls, keys.field, key);
      const target = actions.get(next);
      if (target) {
        scroll.scroll_to_item(target.row);
        keys.move(next, cx);
      }
    })
    .child(v_flex().id("wu-body").flex_1().min_h(0).overflow_y_scrollbar().track_scroll(scroll).children(rows))
    .child(
      div()
        .pt(8)
        .text_size(11.5)
        .line_height("17px")
        .text_color(t.dim)
        .child("Whistle writes changes to whistle.json in Herdr's home; a change that fails flashes on the bar."),
    );
  return keys.frame(body, { fill: true });
}
