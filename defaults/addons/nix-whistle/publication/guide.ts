import type { ShortcutGroup } from "../../../types/whistle.js";
import type { Bindings, Config, Field, Model, Target, World, Step } from "../model.js";
import { managedTarget } from "../focus/targets.js";
import { STANDALONE } from "../shared/projects/selection.js";
import { selectedRows } from "../shared/input/visual-lines.js";
import type { Action } from "../modes/blocks.js";
import { visualBlocks, resizeDirections, recipe } from "../modes/blocks.js";
import { ACTIONS, DEFAULTS, isGroup } from "../bindings/composition.js";
import { configured } from "../bindings/profile.js";
import { keyLabel } from "../shared/whistle/keys.js";
import { reviewHelp } from "../shared/whistle/presentation/pull-requests.js";
import { reviewKeys, shortcuts, headerFor, guideKeys, resizeKeys } from "./shortcuts.js";

export function openGuide(model: Model, world: World, field: Field | null): Step | undefined {
  const keys = guideKeys(model, field, world);
  if (!model.config || !keys.length) {
    return;
  }
  const groups = guide(
    { ...model, config: model.config },
    field,
    managedTarget(field, world),
    world,
    configured({ ...model, field: "tabs" }, world).config,
    configured({ ...model, field: "main" }, world).config,
    headerFor(model, field, world),
  );
  return {
    model,
    handled: true,
    effects: [
      {
        overlay: {
          kind: "dialog",
          mod: "help",
          width: 620,
          height: 560,
          props: {
            whistleGuide: groups,
            guideKeys: keys,
            clientFile:
              world.configFiles?.bindingsSource === "keybindings.json" ? "keybindings.json" : "keybindings.toml",
          },
        },
      },
    ],
  };
}

function guide(
  model: Model & { config: Config },
  field: Field | null,
  target: Target | null,
  world: World,
  list: Config,
  terminal: Config,
  header: ReturnType<typeof headerFor>,
) {
  const { config } = model;
  const groups: Array<ShortcutGroup> = [];
  const group = (title: string, here = false) => {
    const rows: ShortcutGroup["rows"] = [];
    groups.push({ title, rows, here });
    return (shortcut: string, label: string) => {
      if (shortcut) {
        rows.push({ shortcut, label });
      }
    };
  };
  const { declared, own, action, pr, bound } = shortcuts(config, field, world);
  const vertical = own("down", "up");
  const horizontal = own("left", "right");
  const cancel = own("cancel");
  const pick = own("pick");
  const view = world.prView;
  const inPR = field?.block === "prs";
  const selecting = !!model.visual;
  const resizing = !!model.resize;
  const here = (...kinds: Array<Target["kind"]>) => !selecting && !resizing && !!target && kinds.includes(target.kind);

  const movement = group("Movement and modes");
  movement(action("guide"), "Show or hide this guide");
  if (world.desktop) {
    const d = world.desktop;
    movement(d.entry, "Enter Whistle from TYPE");
    movement(d.undo, "Undo a management action in Whistle");
    movement(d.history, "Open history in Whistle");
    const typing = group("Terminal · TYPE");
    typing(d.search, "Find text");
    typing(d.copy, "Copy a selection");
    typing(d.paste, "Paste text");
    typing(d.image, "Paste an image");
    typing(d.all, "Select all");
    typing(d.wordLeft, "Previous word");
    typing(d.wordRight, "Next word");
    typing(d.deleteWord, "Delete the previous word");
    typing(d.start, "Start of line");
    typing(d.end, "End of line");
    typing(d.deleteToStart, "Delete to the start of the line");
    const browser = group("Browser · WebKit", field?.block === "browser");
    for (const [action, label] of Object.entries({
      address: "Focus the address bar",
      submit: "Open the address or find next",
      search: "Find on this page",
      "shift-submit": "Find previous",
      cancel: "Dismiss Find, a notice or address editing",
      back: "Previous page",
      forward: "Next page",
      reload: "Reload or stop loading",
      leave: "Return the keyboard to Whistle",
      close: "Close the browser view",
    })) {
      browser((d.browser?.[action] ?? []).map(keyLabel).join(" / "), label);
    }
  }
  for (const [name, { label, kind }] of Object.entries(ACTIONS)) {
    if (kind === "field" || kind === "move") {
      movement(own(name), label);
    }
  }
  movement(cancel, "Cancel a sequence or go back inside a utility");
  const focus = group("Jump to a view");
  const edges = group("List navigation");
  const kind = model.visual?.kind ?? "session";
  const sessions = group(`${visualBlocks[kind].label} · Visual Line`, selecting);
  sessions(own(...Object.keys(visualBlocks[kind].motion)), "Extend or shrink the selection");
  // The shipped defaults for g and G differ between a terminal and a list.
  // Read the same composed maps that are used for routing in both places.
  const contentEdges: Array<string> = [];
  const rowEdges: Array<string> = [];
  const navigation = (map: Bindings, prefix: Array<string> = []) => {
    for (const [k, item] of Object.entries(map)) {
      const path = [...prefix, keyLabel(k)];
      if (isGroup(item)) {
        navigation(item.map, path);
      } else if (item.source === DEFAULTS && (item.run === "whistle.row-start" || item.run === "whistle.row-end")) {
        rowEdges.push(path.join(" "));
        edges(path.join(" "), item.label);
      } else if (item.source === DEFAULTS && (item.run === "whistle.first" || item.run === "whistle.last")) {
        const horizontal =
          !prefix.length &&
          (list.bindings.normal["row-start"].includes(k) || list.bindings.normal["row-end"].includes(k));
        if (!horizontal) {
          contentEdges.push(path.join(" "));
        }
        edges(path.join(" "), item.label + (horizontal ? " in a horizontal row" : " in a list"));
        if (!horizontal || visualBlocks[kind].move !== "vertical") {
          sessions(path.join(" "), `Extend to the ${item.run === "whistle.first" ? "first" : "last"} ${kind}`);
        }
      }
    }
  };
  navigation(inPR ? config.map : list.map);
  sessions(action("skip"), `Skip or restore the current ${kind}`);
  if (!model.visual || selectedRows(model.visual).length) {
    sessions(action("close"), `Review and close selected ${kind}s`);
  }
  sessions(action("visual"), "Leave Visual Line");
  sessions(cancel, "Cancel without closing anything");

  groups.push(
    ...reviewHelp(
      inPR ? (view ?? { page: "list", lines: 0 }) : undefined,
      {
        ...reviewKeys(pr, config, bound),
        regions: action("fold", "expand"),
        contentEdges: contentEdges.join(" / "),
        rowEdges: rowEdges.join(" / "),
        pick,
        cancel,
        type: own("type"),
        move: vertical,
        pan: horizontal,
        visual: action("visual"),
        skip: action("skip"),
        close: action("close"),
        guide: action("guide"),
      },
      "guide",
    ),
  );

  const title = !header
    ? "Space headers"
    : header.folded
      ? "Folded Space"
      : header.count
        ? "Expanded Space"
        : "Empty Space";
  const headers = group(`Spaces · ${title}`, here("project"));
  if (header?.batch) {
    headers(
      header.batch,
      header.count === 1 ? "Review closing this session" : `Review closing all ${header.count} visible sessions`,
    );
  }
  if (!header || header.select) {
    headers(action("visual"), "Select sessions within this expanded Space");
  }
  headers(action("fold"), header?.folded ? "Expand this Space" : header ? "Fold this Space" : "Toggle a Space");
  if (!header || header.folded) {
    headers(action("expand"), "Expand a Space");
  }
  if (!header || target?.firstSession) {
    headers(pick, "Focus the first session");
  }
  headers(action("create"), "New session");
  if (!header || target?.id !== STANDALONE) {
    headers(action("edit"), "Edit saved Space");
  }

  // The guide also teaches other views. In the active group offer only
  // operations that can act on its current row.
  function rows(title: string, kind: Target["kind"], labels: Array<[Exclude<Action, "cancel">, string]>) {
    const active = here(kind);
    const add = group(title, active);
    for (const [name, label] of labels) {
      if (!active || recipe(target, name, world)) {
        add(name === "pick" ? pick : name === "fold" ? action("fold", "expand") : action(name), label);
      }
    }
    return add;
  }
  rows("Spaces · Session rows", "session", [
    ["visual", "Select sessions across visible Spaces"],
    ["pick", "Focus this session's terminal"],
    ["create", "New session"],
    ["edit", "Edit session"],
    ["rename", "Rename session"],
    ["close", "Review closing this session"],
  ]);
  const pane = rows("Panes", "pane", [
    ["fullscreen", "Toggle fullscreen for this pane"],
    ["visual", "Select visible panes in split order"],
    ["create", "Split right"],
    ["close", "Close pane"],
  ]);
  pane(own("type"), "Type in the terminal");
  rows("Agents", "agents", [
    ["visual", "Select visible agents and helpers"],
    ["fold", "Toggle / expand helpers"],
    ["pick", "Focus agent or peek at a helper"],
    ["create", "Start agent"],
    ["rename", "Rename agent"],
    ["close", "Review and close agent"],
  ]);
  const tabs = rows("Tabs", "tab", [
    ["visual", "Select tabs in this session"],
    ["create", "New tab"],
    ["close", "Close tab"],
  ]);
  tabs(horizontal, "Previous / next tab");

  const tool = group("Utilities · Strip, frame and contents", here("frame", "utilities") || (here("utility") && !inPR));
  tool(pick, "Toggle from strip · enter frame · activate row");
  tool(action("fullscreen"), "Toggle fullscreen from the utility frame");
  tool(action("edit"), "Edit the Browser address");
  tool(own("type"), "Edit the selected input inside a utility");
  tool(cancel, "Leave fullscreen or go back one level");
  tool(action("close"), "Close the selected open utility");

  const resize = group(
    model.resize?.kind === "sidebar"
      ? "Resize · Sidebar"
      : model.resize?.kind === "panel"
        ? "Resize · Utility"
        : model.resize
          ? "Resize · Panes"
          : "Resize · Panes, utilities and sidebar",
    resizing,
  );
  resize(resizeKeys(config, "left", "right").join(" / "), "Move a vertical divider (pane, utility or sidebar)");
  if (!model.resize || resizeDirections[model.resize.kind].includes("down")) {
    resize(resizeKeys(config, "down", "up").join(" / "), "Move a horizontal divider (pane or stacked utility)");
  }
  if (world.desktop) {
    resize(world.desktop.entry, "Finish resizing");
  }
  if (model.resize?.kind !== "panel") {
    resize(own("type"), "Resume typing in the terminal");
  }

  const dialog = group("Dialogs · Whistle");
  const aliases = world.desktop?.dialog;
  const show = (name: string, fallback: string, label: string) => {
    const keys = aliases ? (aliases[name] ?? []).map(keyLabel) : [fallback];
    dialog(keys.map((k) => (name === "first" ? k + " " + k : k)).join(" / "), label);
  };
  show("left", "h / ←", "Move left");
  show("down", "j / ↓", "Move down");
  show("up", "k / ↑", "Move up");
  show("right", "l / →", "Move right");
  show("next", "Tab", "Next control");
  show("previous", "Shift+Tab", "Previous control");
  show("first", "g", "First choice");
  show("last", "G", "Last choice");
  show("row-start", "0 / ^", "Start of a row");
  show("row-end", "$", "End of a row");
  show("page-up", "Page Up", "Scroll up a page");
  show("page-down", "Page Down", "Scroll down a page");
  show("edit", "i", "Edit the selected input");
  show("pick", "Enter", "Activate the selected control");
  show("cancel", "Esc", "Close a dialog or go back");
  show("filter", "/", "Filter this guide");
  show("close-tab", "Ctrl+D", "Close the selected tab in the picker");
  for (let n = 1; n <= 9; n++) {
    show("agent-" + n, String(n), "New menu · launch installed agent " + n);
  }

  const custom = group("Personal, layout and mod mappings");
  const mapped = (map: Bindings, prefix: Array<string>, add: ReturnType<typeof group>) => {
    for (const [key, binding] of Object.entries(map)) {
      if (!prefix.length && declared[key]) {
        continue;
      }
      const path = [...prefix, keyLabel(key)];
      if (isGroup(binding)) {
        const name = binding.name ?? path.join(" ");
        mapped(binding.map, path, group(name === "Go to" ? "List navigation" : `${name} · Menu`));
        continue;
      }
      const shortcut = path.join(" ");
      if (
        binding.source === DEFAULTS &&
        ["whistle.first", "whistle.last", "whistle.row-start", "whistle.row-end"].includes(binding.run)
      ) {
        continue;
      }
      if (prefix.length) {
        add(shortcut, binding.label);
      } else if (binding.source !== DEFAULTS) {
        custom(shortcut, binding.label);
      } else if (binding.run === "terminal.scroll" && binding.args?.pages) {
        movement(
          shortcut,
          Number(binding.args.pages) < 0 ? "Page up in a terminal or utility" : "Page down in a terminal or utility",
        );
      } else if (binding.run.startsWith("whistle.resize")) {
        resize(shortcut, "Enter Resize on a pane, utility or sidebar");
      } else if (binding.run === "terminal.search") {
        pane(shortcut, binding.label);
      } else if (binding.run === "terminal.scroll") {
        continue;
      } else {
        focus(shortcut, binding.label);
      }
    }
  };
  for (const key of [...terminal.bindings.normal.first, ...terminal.bindings.normal.last]) {
    const binding = terminal.map[key];
    if (binding && !isGroup(binding) && binding.run === "terminal.scroll" && binding.source === DEFAULTS) {
      pane(keyLabel(key), binding.label);
    }
  }
  mapped(config.map, [], focus);
  const local = group(field?.label ?? "Current view", true);
  for (const [key, written] of Object.entries(declared)) {
    local(keyLabel(key), field?.keys?.[written] ?? written);
  }
  return groups.filter((g) => g.rows.length).sort((a, b) => Number(b.here) - Number(a.here));
}
