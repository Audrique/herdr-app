import { sameOrder } from "../shared/input/selection.js";
import type { Context, ScrollWheelEvent, Task } from "gpui-kit";
import { ScrollHandle } from "gpui-base";
import { run } from "herdr";

interface Edges {
  left: Array<string>;
  right: Array<string>;
}

export class TabViewport {
  readonly scroll = ScrollHandle.new();
  private swipe = { acc: 0, steps: 0, at: 0, last: 0 };
  private ids: Array<string> = [];
  private widths = new Map<string, number>();
  private measuring?: Task;
  private selected?: string;
  private active = -1;
  private width?: number;
  edges: Edges = { left: [], right: [] };

  update(ids: Array<string>, selected: string | undefined, width: number | undefined, cx: Context) {
    const active = selected === undefined ? -1 : ids.indexOf(selected);
    if (selected !== this.selected || active !== this.active) {
      this.active = active;
      this.selected = selected;
      if (active >= 0) {
        this.scroll.scroll_to_item(active);
      }
    } else if (width === this.width && sameOrder(ids, this.ids)) {
      return;
    }
    this.width = width;
    this.ids = ids;
    const present = new Set(ids);
    for (const id of this.widths.keys()) {
      if (!present.has(id)) {
        this.widths.delete(id);
      }
    }
    this.edges = {
      left: this.edges.left.filter((id) => present.has(id)),
      right: this.edges.right.filter((id) => present.has(id)),
    };
    this.measuring?.cancel();
    this.measuring = undefined;
    this.measure(cx);
  }

  resize(cx: Context, tab?: { id: string; index: number; width: number }) {
    if (tab) {
      if (this.ids[tab.index] !== tab.id) {
        return;
      }
      this.widths.set(tab.id, tab.width);
    }
    // A rename or a status dot on an earlier tab can push the active one out.
    if (this.active >= 0 && (!tab || tab.index <= this.active)) {
      this.scroll.scroll_to_item(this.active);
      cx.notify();
    }
    this.measure(cx);
  }

  // scroll_to_item runs after layout. A timer can still see the previous
  // offset, and a scroll without a resize won't trigger a size observer.
  measure(cx: Context, attempt = 0) {
    if (!this.ids.length || this.measuring) {
      return;
    }
    this.measuring = cx.timer.after(30 * 2 ** attempt, (cx) => {
      this.measuring = undefined;
      // Size observers schedule a fresh measurement when the strip gets space.
      const next = this.hidden();
      const id = this.selected;
      if (
        attempt < 4 &&
        id &&
        (next.left.includes(id) || next.right.includes(id)) &&
        (this.widths.get(id) ?? Infinity) <= this.scroll.viewport_size().width
      ) {
        // Only re-read the position. Never issue another scroll over user input.
        this.measure(cx, attempt + 1);
        return;
      }
      if (!sameOrder(next.left, this.edges.left) || !sameOrder(next.right, this.edges.right)) {
        this.edges = next;
        cx.notify();
      }
    });
  }

  // Tabs at least partly scrolled out of view on each side, nearest first.
  private hidden() {
    const off = this.scroll.offset().x,
      view = this.scroll.viewport_size().width;
    const left: Array<string> = [],
      right: Array<string> = [];
    if (view <= 0) {
      return { left, right };
    }
    let x = 0;
    for (const id of this.ids) {
      const w = this.widths.get(id);
      if (w === undefined) {
        return this.edges;
      }
      if (x < off - 1) {
        left.push(id);
      } else if (x + w > off + view + 1) {
        right.push(id);
      }
      x += w;
    }
    return { left: left.reverse(), right };
  }

  // One tab per wheel notch. A touchpad or smooth-scrolling mouse sends many
  // small events per gesture: a short swipe or one smoothed notch (about
  // 25 px) switches one tab, a longer swipe keeps going a tab per 60 px, at
  // most one every 100 ms so each shows.
  wheel(e: ScrollWheelEvent) {
    if (e.delta_lines) {
      if (e.delta_lines.y) {
        run(e.delta_lines.y > 0 ? "tab.prev" : "tab.next");
      }
      return;
    }
    const s = this.swipe,
      now = Date.now();
    // Phases often arrive only as moves (a macOS touchpad included): a pause
    // or a turn starts a new gesture.
    if (e.touch_phase === "started" || now - s.at > 250 || e.delta.y * s.acc < 0) {
      Object.assign(s, { acc: 0, steps: 0 });
    }
    s.at = now;
    s.acc += e.delta.y;
    const need = s.steps ? 60 : 20;
    if (Math.abs(s.acc) < need || now - s.last < 100) {
      return;
    }
    s.acc -= Math.sign(s.acc) * need;
    s.steps++;
    s.last = now;
    run(e.delta.y > 0 ? "tab.prev" : "tab.next");
  }
}
