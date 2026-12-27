import { STANDALONE } from "../shared/projects/selection.js";
import { spaceAvatar } from "../shared/appearance/avatar.js";
import type { SpaceInfo } from "herdr";
import type { Theme } from "../../../frontend.js";
import type { Project } from "../shared/projects/configuration.js";
import { div, svg } from "gpui-kit";
import { h_flex } from "gpui-base";
import { openOverlay, setShared, shared } from "herdr";
import { directory } from "../shared/projects/configuration.js";

interface Group<Row> {
  path: string | null;
  name: string;
  folded: boolean;
  sessions: Array<Row>;
}

// Keep native IDs for space.select. The most specific local project owns a session.
type Location = Pick<SpaceInfo, "folder" | "project"> & { machine?: string | null };
export function groupSessions<Row extends { w: Location }>(projects: Array<Project>, rows: Array<Row>) {
  const folded = new Set(shared("nix-whistle.folded-projects") ?? []);
  const groups: Array<Group<Row> & { path: string }> = [];
  for (const p of projects) {
    const path = directory(p.folder);
    if (path) {
      groups.push({ name: p.name, path, folded: folded.has(path), sessions: [] });
    }
  }
  const byDepth = [...groups].sort((a, b) => b.path.length - a.path.length);
  const other: Group<Row> = { name: "Standalone", path: null, folded: folded.has(STANDALONE), sessions: [] };
  for (const row of rows) {
    const { machine, folder, project } = row.w;
    const path = !machine && directory(folder);
    const group =
      (!machine && groups.find((p) => p.path === project)) ||
      (path && byDepth.find((p) => path === p.path || path.startsWith(p.path === "/" ? "/" : p.path + "/")));
    (group || other).sessions.push(row);
  }
  return [...groups, other];
}

export function projectHeader(group: Group<unknown>, t: Theme, collapsed: boolean, selected: boolean) {
  const { path, name, folded, sessions } = group;
  const key = path ?? STANDALONE;
  const label = path ? `${name} · ${path}` : "Standalone sessions";
  const shortcuts = shared("whistle")?.welcome;
  const toggle = shortcuts?.fold || (folded && shortcuts?.expand);
  const header = h_flex()
    .id(path ? `project:${path}` : "standalone-sessions")
    .h(path ? 26 : 30)
    .px(collapsed ? 2 : 8)
    .flex_none()
    .items_center()
    .rounded(6)
    .gap(collapsed ? 2 : 7)
    .when(collapsed, (el) => el.justify_center())
    .text_size(11.5)
    .text_color(selected ? t.accent : t.muted)
    .tooltip(`${label} · Click${toggle ? " or " + toggle : ""} to ${folded ? "expand" : "collapse"}`)
    .cursor_pointer()
    .hover((s) => s.bg(t.hover))
    .on_click(() => {
      const folds = new Set(shared("nix-whistle.folded-projects") ?? []);
      if (!folds.delete(key)) {
        folds.add(key);
      }
      setShared("nix-whistle.project", key);
      setShared("nix-whistle.folded-projects", [...folds]);
    })
    .child(
      svg(`mods/workspace-chrome/chevron-${folded ? "right" : "down"}.svg`)
        .size(11)
        .flex_none()
        .text_color(t.dim),
    )
    .when(!!path, (el) =>
      el.child(
        svg("mods/workspace-chrome/folder.svg")
          .size(collapsed ? 12 : 14)
          .flex_none()
          .text_color(selected ? t.accent : t.muted),
      ),
    )
    .when(!collapsed || !!path, (el) =>
      el.child(
        div()
          .font_medium()
          .min_w(0)
          .truncate()
          .child(collapsed ? spaceAvatar(name) : name),
      ),
    )
    .when(folded && !collapsed, (el) => el.child(div().flex_none().text_color(t.dim).child(String(sessions.length))));
  if (path) {
    return header;
  }
  return header
    .mt(4)
    .pr(collapsed ? 2 : 0)
    .border_t(1)
    .border_color(t.border)
    .child(div().flex_1())
    .child(
      h_flex()
        .id("new-standalone-session")
        .size(collapsed ? 22 : 26)
        .flex_none()
        .rounded(7)
        .items_center()
        .justify_center()
        .text_color(t.dim)
        .hover((s) => s.bg(t.selected).text_color(t.foreground))
        .tooltip("New standalone session · n")
        .on_click((_e, cx) => {
          cx.stop_propagation();
          openOverlay({
            kind: "dialog",
            mod: "nix-space-session",
            width: 540,
            height: 400,
            props: { action: "New session", target: STANDALONE },
          });
        })
        .child(svg("mods/workspace-chrome/plus.svg").size(15)),
    );
}
