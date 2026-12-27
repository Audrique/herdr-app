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
import { shortcuts, headerFor, guideKeys, resizeKeys } from "./shortcuts.js";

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
  const { declared, own, action, pr } = shortcuts(config, field, world);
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
    const browser = group("Browser · Linux profile", field?.block === "browser");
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
      close: "Close the browser profile window",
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
  const last: Array<string> = [];
  const kind = model.visual?.kind ?? "session";
  const sessions = group(`${visualBlocks[kind].label} · Visual Line`, selecting);
  sessions(own(...Object.keys(visualBlocks[kind].motion)), "Extend or shrink the selection");
  // The shipped defaults for g and G differ between a terminal and a list.
  // Read the same composed maps that are used for routing in both places.
  const navigation = (map: Bindings, prefix: Array<string> = []) => {
    for (const [k, item] of Object.entries(map)) {
      const path = [...prefix, keyLabel(k)];
      if (isGroup(item)) {
        navigation(item.map, path);
      } else if (item.source === DEFAULTS && (item.run === "whistle.first" || item.run === "whistle.last")) {
        const horizontal =
          !prefix.length &&
          (list.bindings.normal["row-start"].includes(k) || list.bindings.normal["row-end"].includes(k));
        if (!horizontal && item.run === "whistle.last") {
          last.push(path.join(" "));
        }
        edges(path.join(" "), item.label + (horizontal ? " in a horizontal row" : " in a list"));
        if (!horizontal || visualBlocks[kind].move !== "vertical") {
          sessions(path.join(" "), `Extend to the ${item.run === "whistle.first" ? "first" : "last"} ${kind}`);
        }
      }
    }
  };
  navigation(list.map);
  const activateLast = last.length && pick ? `${last.join(" / ")} ${pick}` : "";
  sessions(action("skip"), `Skip or restore the current ${kind}`);
  if (!model.visual || selectedRows(model.visual).length) {
    sessions(action("close"), `Review and close selected ${kind}s`);
  }
  sessions(action("visual"), "Leave Visual Line");
  sessions(cancel, "Cancel without closing anything");

  const diff = group("Pull requests · Diff", inPR && view?.page === "diff");
  diff(pr("previous-file"), "Previous file");
  diff(pr("next-file"), "Next file");
  diff(pr("browse-files"), "Browse files without leaving the diff");
  if (!inPR || view?.hunks !== false) {
    diff(pr("previous-hunk"), "Previous hunk");
    diff(pr("next-hunk"), "Next hunk");
  }
  diff(horizontal, "Pan left / right");
  diff(vertical, view?.lines ? "Extend selection within this hunk" : "Move between lines and threads");
  const selected = inPR && view?.page === "diff" ? view.row : undefined;
  if (selected === "back") {
    diff(pick, "Return to Changes");
  } else if (selected === "thread") {
    diff([pick, own("type")].filter(Boolean).join(" / "), "Open the selected thread");
  } else if (selected !== "heading") {
    diff(action("visual"), view?.lines ? "Cancel Visual Line" : "Start Visual Line");
    diff(
      [pick, own("type"), pr("comment")].filter(Boolean).join(" / "),
      view?.lines ? "Comment on the selection" : "Draft a comment on a code line",
    );
  }
  diff(pr("review"), "Review local comments");
  diff(cancel, view?.lines ? "Cancel selection" : "Back to the previous view");

  const files = group("Pull requests · File browser", inPR && view?.page === "browse");
  files(vertical, "Choose a changed file");
  files(own("type"), "Filter by current or previous path");
  if (!inPR || view?.page !== "browse" || view.action === "batches") {
    files(horizontal, "Previous / next batch on PRs with over 100 files");
  }
  files(pick, "Open selected file");
  files(cancel, "Keep reading the current file");
  files(pr("browse-files"), "Close the file browser");

  const screen = inPR ? view?.page : undefined;
  const parent = [pr("back"), cancel].filter(Boolean).join(" / ");
  const range = group("Pull requests · Visual Line", inPR && typeof view?.pulls === "number");
  range(vertical, "Extend or shrink the PR selection");
  range(action("skip"), "Skip or restore the current PR");
  if (view?.pulls !== 0) {
    range(pr("merge-options"), "Review merging selected PRs in list order");
    range(action("close"), "Review closing selected PRs on GitHub");
  }
  range(cancel, "Cancel selection");
  const listKeys = group(
    "Pull requests · Session list",
    (!screen && inPR) || (screen === "list" && typeof view?.pulls !== "number") || screen === "ready",
  );
  listKeys(action("visual"), "Select open PRs");
  listKeys(vertical, "Choose a PR, stack or section");
  listKeys(pick, "Open a PR, preview a stack or toggle a PR group");
  listKeys(activateLast, "Refresh the list from GitHub");
  listKeys(parent, "Return to the panel frame");

  const batch = group("Pull requests · Selected PRs", screen === "batch");
  if (view?.action !== "progress") {
    batch(vertical, "Inspect selected PRs and actions");
    batch(pick, view?.action === "result" ? "Refresh pull requests" : "Activate the selected action");
    batch(parent, view?.action === "result" ? "Refresh pull requests" : "Go back without submitting");
  } else {
    batch(action("guide"), "Close this guide to see progress");
  }

  const overview = group("Pull requests · Overview", screen === "detail");
  overview(pr("browse-files"), "Jump to Changes");
  if (screen !== "detail" || view?.action === "merge") {
    overview(pr("merge-options"), "Review merge options when available");
  }
  overview(vertical, "Move between actions, checks and reviews");
  overview(horizontal, "Select Overview or Changes");
  overview(pick, "Activate the selected tab or action");
  overview(own("type"), "Draft a comment");
  overview(pr("review"), "Review local comments");
  overview(activateLast, "Refresh this PR from GitHub");
  overview(parent, "Return to the previous view");

  const changes = group("Pull requests · Changes", screen === "files");
  changes(vertical, "Choose a file or another batch");
  changes(pr("browse-files"), "Open the file browser and diff");
  changes(horizontal, "Select Overview or Changes");
  changes(pick, "Open a file or activate the selected tab");
  changes(pr("review"), "Review local comments");
  changes(own("type"), "Draft a comment on the PR");
  changes(parent, "Return to Overview");

  const stack = group("Pull requests · Stack", screen === "stack");
  stack(vertical, "Move between layers");
  stack(pick, "Open a layer or review the selected action");
  if (screen !== "stack" || view?.action === "merge") {
    stack(pr("merge-options"), "Review merging the entire stack");
  }
  if (screen !== "stack" || view?.action === "extend" || view?.action === "create") {
    stack(
      activateLast,
      screen !== "stack"
        ? "Review creating or extending a stack"
        : view?.action === "extend"
          ? "Review additions to this stack"
          : "Review creating a GitHub stack",
    );
  }
  stack(parent, "Return without changing the stack");

  const merge = group("Pull requests · Merge options", screen === "merge");
  merge(vertical, "Choose a merge method");
  merge(pick, "Review the choice before confirming");
  merge(parent, "Return without merging");

  const confirm = group(
    "Pull requests · Confirmations",
    ["confirm", "confirm-action", "deliver"].includes(screen ?? ""),
  );
  confirm(vertical, "Move from Cancel to the action");
  confirm(pick, "Activate the selected choice");
  confirm(parent, "Cancel and go back");

  const compose = group("Pull requests · Links and comments", ["link", "edit", "conversation"].includes(screen ?? ""));
  compose(own("type"), "Enter a link or edit a comment");
  compose(vertical, "Move through comments and actions");
  compose(pick, "Choose an action");
  if (screen !== "link") {
    compose(pr("review"), "Review local comments");
  }
  compose(parent, "Return to the previous view");

  const drafts = group("Pull requests · Review and handoff", ["review", "agents"].includes(screen ?? ""));
  drafts(vertical, "Select a draft, agent or action");
  drafts(pick, "Open a draft or review a delivery");
  drafts(parent, "Return to the previous view");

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
  tool(own("type"), "Edit the selected input inside a utility");
  tool(cancel, "Back one level");
  tool(action("close"), "Close the selected open utility");

  const resize = group(
    model.resize?.kind === "sidebar"
      ? "Resize · Sidebar"
      : model.resize
        ? "Resize · Panes"
        : "Resize · Panes and sidebar",
    resizing,
  );
  resize(resizeKeys(config, "left", "right").join(" / "), "Move a vertical divider or resize the sidebar");
  if (!model.resize || resizeDirections[model.resize.kind].includes("down")) {
    resize(resizeKeys(config, "down", "up").join(" / "), "Move a horizontal pane divider");
  }
  resize(own("type"), "Resume typing in the terminal");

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
      if (binding.source === DEFAULTS && ["whistle.first", "whistle.last"].includes(binding.run)) {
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
        resize(shortcut, "Enter Resize on a pane or sidebar");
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
