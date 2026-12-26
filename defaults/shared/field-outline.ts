import type { Color, Element, MouseMoveEvent } from "gpui-kit";
import type { LayoutNode } from "../frontend.js";
import { div } from "gpui-kit";
import { layout, setShared, shared, window } from "herdr";

function* visibleBlocks(node: LayoutNode | undefined): Generator<LayoutNode> {
  if (!node || node.hidden) {
    return;
  }
  if (node.type === "block") {
    yield node;
    return;
  }
  const children = node.children ?? [];
  if (node.type === "stack") {
    yield* visibleBlocks(children.find((c) => !c.hidden && c.id === node.active) ?? children.find((c) => !c.hidden));
  } else {
    for (const child of children) {
      yield* visibleBlocks(child);
    }
  }
}

function paneFrame(blocks: Array<LayoutNode>) {
  return blocks.find((b) => b.content?.tab != null && b.content.pane)?.content?.pane;
}

export function dialogMode(typing: boolean) {
  const blocks = [...visibleBlocks(layout())];
  const frame = paneFrame(blocks);
  const mode = typing ? "type" : "whistle";
  return {
    badge: mode.toUpperCase(),
    color: frame?.selection_outline?.[mode],
    width: frame?.border?.width ?? 1,
    height: blocks.find((b) => b.id === "whistle-bar")?.size?.px ?? 22,
  };
}

// Only physical motion grants the pointer priority over the keyboard outline.
// A drag handler can forward ordinary movement instead of registering twice.
export function rowHover(field: string, key: string) {
  setShared(key, null);
  const move = (id: string, event: MouseMoveEvent) => {
    if (event.pressed_button) {
      return;
    }
    const state = shared("whistle");
    if (state?.mode !== "whistle" || state.field !== field || state.resize || state.visual) {
      return;
    }
    if (shared(key) !== id) {
      setShared(key, id);
    }
  };
  return {
    move,
    track(row: Element, id: string, draggable = false) {
      if (!draggable) {
        row = row.on_mouse_move((e) => move(id, e));
      }
      return row.on_hover((over) => {
        if (!over && shared(key) === id) {
          setShared(key, null);
        }
      });
    },
    retain(visible: (id: string) => boolean) {
      const id = shared(key);
      if (id && (!window()?.active || !visible(id as string))) {
        setShared(key, null);
      }
    },
  };
}

// A renderer supplies its Whistle block ID and one selected item key. The
// returned decorator can also target a visible stand-in for a folded item.
export function fieldOutline(field: string | undefined, selected: string | boolean | null | undefined, accent?: Color) {
  const unchanged = (el: Element) => el;
  if (!field || selected == null) {
    return unchanged;
  }
  const state = shared("whistle");
  if (
    state?.v !== 1 ||
    state.mode !== "whistle" ||
    state.enabled !== true ||
    state.inert != null ||
    state.onTerminal !== false ||
    state.field !== field
  ) {
    return unchanged;
  }

  const blocks = [...visibleBlocks(layout())];
  const frame = paneFrame(blocks);
  const style = frame?.selection_outline;
  const width = frame?.border?.width;
  if (
    !(width! > 0) ||
    !style?.whistle ||
    !style.whistle_anchor ||
    !blocks.some((b) => b.id === style.whistle_anchor && b.content?.mod)
  ) {
    return unchanged;
  }

  const color = accent ?? (state.resize === "sidebar" ? (style.resize ?? style.whistle) : style.whistle);
  // Paint inside the resting bounds; a border on the item would change its layout.
  return (el: Element, item: string | boolean | null, radius: number, secondary?: Color) => {
    const stroke = item === selected ? color : secondary;
    return stroke
      ? el.relative().child(div().absolute().inset_0().rounded(radius).border(width!).border_color(stroke))
      : el;
  };
}
