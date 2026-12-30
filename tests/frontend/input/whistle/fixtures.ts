import { baseWorld, defaults } from "../../fixtures/whistle";
import type { Model, Run, Step, World, Effect } from "../../../../defaults/addons/nix-whistle/model";
import type { LayoutNode } from "../../../../defaults/frontend";
import assert from "node:assert/strict";
import { entryKey, fieldKey } from "../../../../defaults/addons/nix-whistle/focus/fields";
import { start } from "../../../../defaults/addons/nix-whistle/model";
import { step } from "../../../../defaults/addons/nix-whistle/router";
import { desktopKeys } from "../../../../defaults/addons/nix-whistle/publication/shortcuts";

function panelOf(layout: LayoutNode) {
  let current = layout;
  for (const id of ["work", "work-body", "sheet", "panel"]) {
    current = required(current.children?.find((node) => node.id === id));
  }
  return current;
}

export function required<T>(value: T) {
  assert.ok(value !== undefined && value !== null);
  return value;
}

export function overlay(out: Step) {
  return out.effects.find((e) => "overlay" in e)?.overlay;
}

export function guideProps(out: Step) {
  const view = required(overlay(out));
  assert.equal(view.mod, "help");
  return view.props;
}

export function publication(out: Step) {
  return required(out.effects.find((e) => "setShared" in e && e.setShared === "whistle")).value;
}

export function navigation(out: Step) {
  return required(publication(out).navigation);
}

export function confirmed(out: Step) {
  const view = required(overlay(out));
  assert.equal(view.mod, "confirm");
  return view.props;
}

export function hasAction(e: Effect) {
  return "overlay" in e || "run" in e;
}

export function takesInput(e: Effect) {
  return hasAction(e) || "typeKey" in e;
}

export const agents = entryKey(fieldKey("sheet-side", { part: "agents", selectionField: "agents" }));

export const world = {
  ...baseWorld,
  shared: { [agents]: { v: 3 }, [entryKey("utilities")]: { v: 3 } },
  focused: { shown: null, space: "s", tab: "t", pane: "p", terminal: "t1" },
  paneNavigation: { pane: "p" },
  panes: [{ zoomed: false, pane: "p", tab: "t", terminal: "t1" }],
  spaces: [{ id: "s", tabs: [{ id: "t", settled: false }] }],
  spaceRows: ["s"],
  selectedAgent: "kid",
  spaceGroups: [{ path: "/project", sessions: ["s"] }],
} satisfies World;

export const desktop = desktopKeys(
  [
    { section: "layout:main", keys: "secondary-g", action: "nix-whistle.mode:whistle" },
    { section: "terminal", keys: "f4", action: "terminal.search" },
    { section: "dialog", keys: "f5", action: "dialog.cancel" },
    { section: "widgets.input", keys: "f6", action: "submit" },
    { section: "browser", keys: "f7", action: "browser.search" },
    { section: "mod:nix-whistle", keys: "ctrl-Y", action: "app.history" },
    { section: "global", keys: "f1", action: "send:private" },
    { section: "layout:unrelated", keys: "f9", action: "terminal.search" },
  ],
  "linux",
);

export const clickGuide = (state: Partial<Model> = {}, context: Partial<World> = {}) =>
  step({ ...start(), mode: "whistle", field: "main", ...state }, { command: "shortcuts" }, { ...world, ...context });

export function maybeGuide(field: string, context: Partial<World> = {}, state: Partial<Model> = {}) {
  const view = step({ ...start(), mode: "whistle", field, ...state }, { key: "?" }, { ...world, ...context });
  assert.equal(view.model.field, field);
  const dialog = overlay(view);
  return dialog?.mod === "help" ? dialog.props.whistleGuide : undefined;
}

export function shortcutGuide(...args: Parameters<typeof maybeGuide>) {
  return required(maybeGuide(...args));
}

export function runs(
  field: string,
  keys: string | Array<string>,
  overrides: Partial<World> = {},
  state: Partial<Model> = {},
) {
  let model: Model = { ...start(), mode: "whistle", field, ...state };
  const commands: Array<Run> = [];
  for (const key of keys) {
    const out = step(model, { key }, { ...world, ...overrides });
    model = out.model;
    commands.push(...out.effects.filter((e) => "run" in e));
  }
  assert.equal(model.field, field);
  assert.equal(model.mode, state.mode ?? "whistle");
  return commands;
}

const preferences = {
  actions: { guide: ["shift-q", "f1"], create: ["b"], close: ["d"], visual: ["w"], skip: ["z"], fold: ["o"] },
  review: { "next-file": ["."], "previous-file": [","], comment: ["y"], "merge-options": [] },
};

export const client = { defaults, user: null, bindings: JSON.stringify(preferences) };

export const managed = { configFiles: client };

export const inPane = { ...start(), mode: "whistle", field: "main" } satisfies Model;

const remaps = {
  movement: { type: ["w"], down: ["d", "down"] },
  normal: {
    "menu-tabs": ["B"],
    "menu-spaces": ["Z"],
    "menu-panes": ["W"],
    "menu-agents": ["J"],
    "menu-utilities": ["Y"],
    "focus-spaces": ["o"],
    "page-up": ["pageup"],
    "page-down": ["pagedown"],
    first: ["q"],
    last: ["L"],
    "row-start": ["1"],
    "row-end": ["9"],
    resize: ["b"],
  },
  resize: { left: [","], right: ["."] },
  tabs: { close: ["d"] },
  spaces: { create: ["c"] },
  panes: { "split-down": ["D"] },
  agents: { rename: ["e"] },
  utilities: { prs: ["q"] },
};

export const full = { ...world, configFiles: { defaults, user: null, bindings: JSON.stringify(remaps) } };

export const tabs = { spaces: [{ id: "s", tabs: [{ id: "a" }, { id: "b" }, { id: "hidden", settled: true }] }] };

export const inSpaces = { ...start(), mode: "whistle", field: "spaces" } satisfies Model;

export const review = ["V", "C", "c", "[", "]", "{", "}", "f", "m", "r", "R", "backspace"];

export function utility(child: string) {
  const layout = structuredClone(world.layout);
  const panel = panelOf(layout);
  panel.hidden = false;
  required(panel.children)[0].active = child;
  return { layout, panel };
}
