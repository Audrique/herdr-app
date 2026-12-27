import type { Context } from "gpui-kit";
import { checking, run } from "herdr";
import { preferenceMap } from "../shared/json.js";

function savedPanels() {
  const values = preferenceMap(localStorage.getItem("panels"));
  const panels: Record<string, string | null> = {};
  for (const [id, panel] of Object.entries(values)) {
    if (typeof panel === "string" || panel === null) {
      panels[id] = panel;
    }
  }
  return panels;
}

export class SessionPanels {
  private owner?: string;
  private pending?: { want: string | null };

  save(space: string, value: string | null, panels = savedPanels()) {
    if (checking() || panels[space] === value) {
      return;
    }
    localStorage.setItem("panels", JSON.stringify({ ...panels, [space]: value }));
  }

  private show(value: string | null, cx: Context) {
    const pending = { want: value };
    this.pending = pending;
    // The commands and a reset can both land before the next paint.
    cx.timer.after(1000, (cx) => {
      if (this.pending !== pending) {
        return;
      }
      this.pending = undefined;
      cx.notify();
    });
    if (value) {
      run("layout.select", { stack: "panel-body", child: value });
      run("layout.show", { id: "panel" });
    } else {
      run("layout.hide", { id: "panel" });
    }
  }

  choose(space: string | undefined, value: string | null, cx: Context) {
    if (space) {
      this.save(space, value);
    }
    this.show(value, cx);
  }

  // The first space follows the saved layout clicks. Only a space switch
  // restores a panel from the tab row's own store.
  sync(space: string, now: string | null, enabled: Array<string>, cx: Context) {
    const panels = savedPanels();
    const stored = panels[space];
    if (space !== this.owner) {
      const switching = this.owner !== undefined;
      this.owner = space;
      this.pending = undefined;
      const want = typeof stored === "string" && enabled.includes(stored) ? stored : null;
      if (switching && want !== now) {
        this.show(want, cx);
        return;
      }
    }
    if (this.pending && this.pending.want !== now) {
      return;
    }
    this.pending = undefined;
    // Preserve an unavailable personal panel choice across upgrades.
    if (now !== null || typeof stored !== "string" || enabled.includes(stored)) {
      this.save(space, now, panels);
    }
  }
}
