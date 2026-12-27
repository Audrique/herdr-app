import { isObject, isArray } from "../../../defaults/shared/json";
import layout from "../../../defaults/layouts/main.json";
import { readFileSync } from "node:fs";
import type { World } from "../../../defaults/addons/nix-whistle/model";
import type { LayoutNode } from "../../../defaults/frontend";

export const defaults = readFileSync(
  new URL("../../../defaults/addons/nix-whistle/mappings.json", import.meta.url),
  "utf8",
);
function layoutBlock(node: unknown): node is LayoutNode {
  return (
    isObject(node) &&
    typeof node.id === "string" &&
    typeof node.type === "string" &&
    (node.children === undefined || (isArray(node.children) && node.children.every(layoutBlock)))
  );
}
if (!layoutBlock(layout)) {
  throw new Error("Invalid shipped layout");
}
export const mainLayout: LayoutNode = layout;

export const baseWorld = {
  sticky: true,
  anchorFocused: false,
  keys: null,
  commands: null,
  modMappings: {},
  state: null,
  subscribers: null,
  inputMode: "whistle",
  now: 1,
  platform: "linux",
  layout: mainLayout,
  configFiles: { defaults, user: null },
  shared: {},
  focused: null,
  panes: [],
} satisfies World;
