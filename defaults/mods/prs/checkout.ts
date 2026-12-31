import { visibleMod } from "./shared/desktop/visibility.js";
import { checking, focused, layout, panes, shared, spaces, window } from "herdr";
import type { PaneInfo, SpaceInfo } from "herdr";

export const deliveryHost = { focused, panes, spaces };

export interface Visit {
  key: string;
  space: SpaceInfo;
  cwd: string;
  pane: string;
  terminal: string;
}

export function sameVisit(a?: Visit | null, b?: Visit | null) {
  return a?.key === b?.key && a?.pane === b?.pane && a?.terminal === b?.terminal;
}

export function presented() {
  return !!window()?.visible;
}

export function visitFor(space: SpaceInfo, pane: PaneInfo, cwd: string): Visit | undefined {
  if (!cwd || !pane.terminal || space.machine) {
    return;
  }
  return {
    space,
    cwd,
    pane: pane.pane,
    terminal: pane.terminal,
    key: JSON.stringify([shared("layout"), space.id, cwd, pane.branch]),
  };
}

// A session can show several working folders. Keep reading the checkout
// where PRs opened while that terminal is still in the session. A focus
// change alone must not replace the list or interrupt a request.
export function activeVisit(previous?: Visit | null): Visit | undefined {
  // An unmapped window can still own an existing visit. Closing the
  // utility or replacing its session ends that visit even while hidden.
  if (checking() || (!previous && !presented()) || !visibleMod(layout(), "prs")) {
    return;
  }
  const space = spaces().find((s) => s.active);
  const f = focused();
  if (!space || space.machine || !f || f.shown || f.space !== space.id) {
    return;
  }
  const all = panes();
  const owner =
    previous?.space.id === space.id &&
    all.find(
      (p) =>
        p.pane === previous.pane &&
        p.terminal === previous.terminal &&
        (p.tab === f.tab || space.tabs.some((tab) => tab.id === p.tab)),
    );
  const pane = owner || all.find((p) => p.pane === f.pane && p.tab === f.tab);
  const cwd = pane?.cwd || (pane?.pane === f.pane ? f.cwd : undefined) || space.folder;
  return pane && cwd ? visitFor(space, pane, cwd) : undefined;
}
