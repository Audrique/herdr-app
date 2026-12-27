import { visibleMod } from "./shared/desktop/visibility.js";
import { checking, focused, layout, panes, shared, spaces, window } from "herdr";

export const deliveryHost = { focused, panes, spaces };

export function activeVisit() {
  if (checking() || !window()?.visible || !visibleMod(layout(), "prs")) {
    return;
  }
  const space = spaces().find((s) => s.active);
  const f = focused();
  const pane = panes().find((p) => p.pane === f?.pane);
  const cwd = pane?.cwd || f?.cwd || space?.folder;
  if (
    !space ||
    space.machine ||
    !cwd ||
    !pane?.terminal ||
    !f ||
    f.shown ||
    f.space !== space.id ||
    pane.tab !== f.tab
  ) {
    return;
  }
  return {
    space,
    cwd,
    key: JSON.stringify([shared("layout"), space.id, pane.tab, pane.pane, pane.terminal, cwd, pane.branch]),
  };
}
