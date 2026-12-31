// Share display strings with the Help dialog and mode bar, never
// command arguments, draft text, repository data or terminal contents.
import type { Config, Field, Model, World } from "../model.js";
import { managedTarget, rangeRows } from "../focus/targets.js";
import { resizeDirections, recipe } from "../modes/blocks.js";
import { isGroup } from "../bindings/composition.js";
import { fieldKeys } from "../bindings/sequences.js";
import { canonicalKey, desktopActions, desktopBinding, keyLabel } from "../shared/whistle/keys.js";

// Only publish labels for a fixed set of actions. A personal keys.json
// can contain arbitrary commands, arguments and text sent to the terminal.
export function desktopKeys(keys: World["keys"], platform: World["platform"]) {
  const dialog: Record<string, Array<string>> = {};
  const browser: Record<string, Array<string>> = {};
  for (const binding of keys ?? []) {
    const { section, action } = binding;
    if ((section !== "dialog" && section !== "browser") || !action.startsWith(section + ".")) {
      continue;
    }
    const key = canonicalKey(binding.keys, platform);
    const group = section === "dialog" ? dialog : browser;
    if (key) {
      (group[action.slice(section.length + 1)] ??= []).push(key);
    }
  }
  const visible = (keys ?? []).filter(desktopBinding);
  const bindings = (action: string) =>
    visible
      .filter((k) => k.action === action)
      .map((k) => k.keys.split(/\s+/).map((s) => canonicalKey(s, platform) ?? s));
  const shortcuts = { ...desktopActions };
  for (const [name, action] of Object.entries(desktopActions)) {
    const label = bindings(action)
      .map((chord) => chord.map(keyLabel).join(" "))
      .join(" / ");
    Object.assign(shortcuts, { [name]: label });
  }
  const submit = keys?.find((key) => key.section === "widgets.input" && key.action === "submit");
  return {
    ...shortcuts,
    dialog,
    browser,
    cancel: dialog.cancel?.[0] ? keyLabel(dialog.cancel[0]) : "",
    submit: submit ? keyLabel(canonicalKey(submit.keys, platform) ?? submit.keys) : "",
    entryKeys: bindings(desktopActions.entry).flatMap((keys) => (keys.length === 1 ? keys : [])),
  };
}

export function welcomeKeys(config: Config, world: World) {
  const { bound, primary: action } = shortcuts(config, null, world);
  const primary = (name: string) => bound(name).slice(0, 1).map(keyLabel);
  const picker = config.bindings.normal.picker.find((key) => {
    const binding = config.map[key];
    return (
      binding &&
      !isGroup(binding) &&
      (binding.run === "mod.open:picker" ||
        (binding.run === "mod.open" && Object.values(binding.args ?? {}).includes("picker")))
    );
  });
  return {
    move: ["left", "down", "up", "right"].flatMap(primary).join(" "),
    pan: ["left", "right"].flatMap(primary).join("/"),
    pick: primary("pick").join(""),
    type: primary("type").join(""),
    picker: picker ? keyLabel(picker) : "",
    fold: action("fold"),
    expand: action("expand"),
  };
}

export function guideKeys(model: Model, field: Field | null, world: World) {
  const config = model.config;
  if (!world.sticky || !config || model.sequence || model.utilityInput) {
    return [];
  }
  const { available } = fieldKeys(config, field, world.platform);
  return config.bindings.actions.guide.filter((key) => available(key));
}

export function fullscreenKey(config: Config, field: Field, world: World) {
  if (!recipe(managedTarget(field, world), "fullscreen", world)) {
    return;
  }
  const { press } = fieldKeys(config, field, world.platform);
  const key = config.bindings.actions.fullscreen.find((k) => {
    const { action, review } = press(k, null);
    return action === "fullscreen" && !(review && field.block === "prs");
  });
  return key && keyLabel(key);
}

function lastKey(config: Config) {
  const key = config.bindings.normal.last.find((key) => {
    const binding = config.map[key];
    return binding && !isGroup(binding) && binding.run === "whistle.last";
  });
  return key ? keyLabel(key) : "";
}

export function resizeKeys(config: Config, ...directions: Array<keyof Config["bindings"]["resize"]>) {
  return directions.flatMap((direction) => config.bindings.resize[direction]).map(keyLabel);
}

export function headerFor(model: Model, field: Field | null, world: World) {
  if (!world.sticky || !world.project || field?.block !== "spaces" || !model.config || model.visual || model.resize) {
    return;
  }
  return spaceHeader(model.config, world, rangeRows(world, "session", world.project).length);
}

// An expanded Space, a folded Space and a session row have different
// actions. Resolve the whole sequence before advertising a batch close.
function spaceHeader(config: Config, world: World, count: number) {
  const { primary } = shortcuts(config, null, world);
  const folded = !!world.project && !!world.foldedProjects?.includes(world.project);
  const select = !folded && count ? primary("visual") || undefined : undefined;
  const all = lastKey(config);
  const close = primary("close");
  const batch =
    select && close && (count === 1 || all) ? `${select} ${count === 1 ? "" : all + " "}${close}` : undefined;
  const toggle = primary("fold") || (folded && primary("expand"));
  const create = primary("create");
  const hint = [
    toggle && `${toggle} ${folded ? "expand" : "fold"}`,
    batch ? `${batch} review ${count} session${count === 1 ? "" : "s"}` : select && `${select} select sessions`,
    !select && create && `${create} new session`,
  ].filter(Boolean);
  return { folded, count, select, batch, hint: hint.join(" · ") || "Space" };
}

const labels = (keys: Array<string>) =>
  keys.map((k) => (k === "space" ? "Space" : k === "backspace" ? "Backspace" : keyLabel(k))).join(" / ");

export function shortcuts(config: Config, field: Field | null, world: World) {
  const { declared, available, bound } = fieldKeys(config, field, world.platform);
  const own = (...actions: Array<string>) => labels(actions.flatMap(bound));
  const { actions, review } = config.bindings;
  const active = (name: keyof typeof actions) => actions[name].filter((k) => available(k));
  const action = (...names: Array<keyof typeof actions>) => labels(names.flatMap(active));
  const primary = (name: keyof typeof actions) => labels(active(name).slice(0, 1));
  const reviewKeys = (name: keyof typeof review) => review[name].filter((k) => available(k, true));
  const pr = (name: keyof typeof review) => labels(reviewKeys(name));
  const primaryPr = (name: keyof typeof review) => labels(reviewKeys(name).slice(0, 1));
  return { declared, own, action, pr, available, bound, primary, primaryPr };
}

// The bar and PR toolbar have room for one binding per action. Use
// exactly the same precedence as the guide, including explicit unbinds.
// Only key labels leave the router, never command names or arguments.
export function navigationKeys(config: Config, field: Field, world: World, visual: Model["visual"]) {
  const { primary: button, primaryPr: pr, bound } = shortcuts(config, field, world);
  const resize = (...directions: Array<keyof Config["bindings"]["resize"]>) =>
    directions
      .map((direction) => resizeKeys(config, direction)[0])
      .filter(Boolean)
      .join("/");
  const primary = (action: string) => {
    const key = bound(action)[0];
    return key ? keyLabel(key) : "";
  };
  const end = lastKey(config);
  // An Agents group has a row to open, but no terminal to select or close.
  const target = managedTarget(field, world);
  const pick = field.block === "agents" && !recipe(target, "pick", world) ? "" : primary("pick");
  const left = primary("left"),
    right = primary("right");
  return {
    resize:
      config.bindings.normal.resize
        .filter((key) => {
          const binding = config.map[key];
          return binding && !isGroup(binding) && binding.run.startsWith("whistle.resize");
        })
        .map(keyLabel)[0] ?? "",
    resizePane: resize(...resizeDirections.pane),
    resizeSidebar: resize(...resizeDirections.sidebar),
    panes:
      config.bindings.normal["focus-panes"]
        .filter((key) => {
          const binding = config.map[key];
          return binding && !isGroup(binding) && binding.run === "whistle.focus" && binding.args?.block === "main";
        })
        .map(keyLabel)[0] ?? "",
    move: [primary("down"), primary("up")].filter(Boolean).join("/"),
    left,
    right,
    pan: [left, right].filter(Boolean).join("/"),
    type: primary("type"),
    pick,
    cancel: primary("cancel"),
    end,
    regions: [button("fold"), button("expand")].filter(Boolean).join(" / "),
    visual: visual || recipe(target, "visual", world) ? button("visual") : "",
    skip: button("skip"),
    close: visual || recipe(target, "close", world) ? button("close") : "",
    create: button("create"),
    edit: target?.kind !== "frame" || target.id === "browser" ? button("edit") : "",
    ...reviewKeys(pr, config, bound),
  };
}

export function reviewKeys(
  pr: ReturnType<typeof shortcuts>["pr"],
  config: Config,
  bound: ReturnType<typeof shortcuts>["bound"],
) {
  const end = lastKey(config);
  const down = bound("down")[0];
  const pick = bound("pick")[0];
  return {
    stackAction: end && down && pick ? [end, keyLabel(down), keyLabel(pick)].join(" ") : "",
    previous: pr("previous-file"),
    next: pr("next-file"),
    before: pr("previous-hunk"),
    after: pr("next-hunk"),
    files: pr("browse-files"),
    review: pr("review"),
    refresh: pr("refresh"),
    merge: pr("merge-options"),
    comment: pr("comment"),
    back: pr("back"),
  };
}
