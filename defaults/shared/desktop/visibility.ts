import type { LayoutNode } from "../../frontend.js";

// Match layout::active_child when the saved selection is hidden or gone.
function activeChild(stack: LayoutNode) {
  return (
    stack.children?.find((child) => !child.hidden && child.id === stack.active) ??
    stack.children?.find((child) => !child.hidden)
  );
}

export const stackActive = (stack: LayoutNode) => activeChild(stack)?.id;

export function visibleChildren(node: LayoutNode) {
  if (node.type !== "stack") {
    return (node.children ?? []).filter((child) => !child.hidden);
  }
  const active = activeChild(node);
  return active ? [active] : [];
}

export function* visibleBlocks(node: LayoutNode | undefined): Generator<LayoutNode> {
  if (!node || node.hidden) {
    return;
  }
  if (node.type === "block") {
    yield node;
    return;
  }
  if (node.type === "stack") {
    yield* visibleBlocks(activeChild(node));
    return;
  }
  for (const child of node.children ?? []) {
    yield* visibleBlocks(child);
  }
}

export function visibleMod(node: LayoutNode | undefined, id: string, mod = id) {
  for (const block of visibleBlocks(node)) {
    if (block.id === id && block.content?.mod === mod) {
      return true;
    }
  }
  return false;
}
