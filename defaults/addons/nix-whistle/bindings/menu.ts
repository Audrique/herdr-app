import type { Mapping, Target, World } from "../model.js";
import { recipe, spaceDialog } from "../modes/blocks.js";
import { verbAndBlock } from "./composition.js";
import { selectedPane, visibleSpaces, openTabs } from "../focus/targets.js";

// Keep the target from the menu prefix. Only the shipped actions inherit it;
// custom commands retain their own arguments and targeting rules.
export function menuAction(world: World, target: Target, binding: Mapping) {
  const { run, args } = binding;
  if (target.kind === "stale") {
    return;
  }
  if (run === "tab.new" || (run === "mod.open" && args?.name === "new-menu")) {
    if (target.space !== world.focused?.space) {
      return;
    }
    return recipe(target, "create", world);
  }
  if (target.kind === "utilities" && run.startsWith("sheet-tabs.utility-")) {
    if (target.space !== world.focused?.space) {
      return;
    }
    return { ...binding, run: `${run}:${encodeURIComponent(target.space ?? "")}` };
  }
  if (target.kind === "workspace" && (target.space !== world.focused?.space || target.project !== world.project)) {
    return;
  }
  if (target.kind === "agents" && (run === "sheet-side.close-agent" || run === "sheet-side.rename-agent")) {
    if (!target.id || target.id !== world.selectedAgent) {
      return;
    }
    return recipe(target, run === "sheet-side.close-agent" ? "close" : "rename", world);
  }
  if (target.kind === "tab" && ["tab.close", "tab.rename"].includes(run)) {
    if (!target.id || !openTabs(world).includes(target.id)) {
      return;
    }
    if (run === "tab.close") {
      return recipe(target, "close", world);
    }
    return { ...binding, args: { ...args, id: target.id } };
  }
  if (target.kind === "pane" && ["pane.close", "pane.rename", "pane.split", "pane.zoom", "pane.swap"].includes(run)) {
    const visible = world.paneNavigation?.visible;
    if (!target.id || (visible ? !visible.includes(target.id) : selectedPane(world)?.pane !== target.id)) {
      return;
    }
    if (run === "pane.close") {
      return recipe(target, "close", world);
    }
    return { ...binding, args: { ...args, pane: target.id } };
  }
  if (target.kind === "project" || target.kind === "session") {
    if (run === "space.rename") {
      if (target.kind !== "session" || !target.id || !visibleSpaces(world).includes(target.id)) {
        return;
      }
      return { ...binding, args: { id: target.id } };
    }
    // Without a command catalog the first argument is still in the string.
    const { verb, block } = verbAndBlock(run);
    const mod = args?.name ?? block;
    if (verb === "mod.open" && mod && ["nix-space-edit", "nix-space-remove"].includes(mod)) {
      if (!target.id || !target.path || !visibleSpaces(world).includes(target.id)) {
        return;
      }
      const action = mod === "nix-space-edit" ? "Edit" : "Remove";
      return spaceDialog(action, { initial: target.path });
    }
  }
  return binding;
}
