// Share display strings with the Help dialog and mode bar, never
// command arguments, draft text, repository data or terminal contents.
import type { Bindings, Config, Field, Model, ShortcutGroup, Target, World } from "../../../types/whistle.js";
import { hasSelection, STANDALONE, visualBlocks } from "../focus/capabilities.js";
import { ACTIONS, DEFAULTS, isGroup } from "../bindings/composition.js";
import { declaredKeys, KEYNAV } from "../focus/fields.js";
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
  const { available } = shortcuts(config, field, world);
  return config.bindings.actions.guide.filter((key) => available(key));
}

function lastKey(config: Config) {
  const key = config.bindings.normal.last.find((key) => {
    const binding = config.map[key];
    return binding && !isGroup(binding) && binding.run === "whistle.last";
  });
  return key ? keyLabel(key) : "";
}

function resizeKeys(config: Config, ...directions: Array<keyof Config["bindings"]["resize"]>) {
  return directions.flatMap((direction) => config.bindings.resize[direction]).map(keyLabel);
}

// An expanded Space, a folded Space and a session row have different
// actions. Resolve the whole sequence before advertising a batch close.
export function spaceHeader(config: Config, world: World, count: number) {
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

function shortcuts(config: Config, field: Field | null, world: World) {
  const declared = field?.kind === KEYNAV ? declaredKeys(field, config.own, world.platform).keys : {};
  const bound = (action: string) =>
    (config.keys[action] ?? []).filter((k) => config.own[k] === action && !config.map[k]);
  const own = (...actions: Array<string>) => labels(actions.flatMap(bound));
  // Match the router's precedence. Only PRs can repurpose a default
  // mapping (f for files, r for review). Personal bindings and explicit nulls win.
  const available = (key: string, review = false) => {
    const binding = config.map[key];
    return (
      !config.disabledActions.includes(key) &&
      !config.own[key] &&
      !declared[key] &&
      (!binding || (review && !isGroup(binding) && binding.source === DEFAULTS))
    );
  };
  const { actions, review } = config.bindings;
  const active = (name: keyof typeof actions) => actions[name].filter((k) => available(k));
  const action = (...names: Array<keyof typeof actions>) => labels(names.flatMap(active));
  const primary = (name: keyof typeof actions) => labels(active(name).slice(0, 1));
  const reviewKeys = (name: keyof typeof review) => review[name].filter((k) => available(k, true));
  const pr = (name: keyof typeof review) => labels(reviewKeys(name));
  const primaryPr = (name: keyof typeof review) => labels(reviewKeys(name).slice(0, 1));
  return { declared, own, action, pr, available, bound, primary, primaryPr };
}

// Only label menu entries which still point at that utility after
// layering personal mappings. Hidden or disabled tools have no entry.
export function utilityShortcuts(config: Pick<Config, "map" | "bindings" | "own">) {
  const hints: Record<string, string> = {};
  for (const prefix of config.bindings.normal["menu-utilities"]) {
    const group = config.map[prefix];
    if (!isGroup(group)) {
      continue;
    }
    for (const [id, keys] of Object.entries(config.bindings.utilities)) {
      for (const key of keys) {
        const binding = group.map[key];
        if (
          binding &&
          !isGroup(binding) &&
          binding.run === `sheet-tabs.utility-${id}` &&
          config.own[key] !== "cancel"
        ) {
          hints[id] ??= `${keyLabel(prefix)} ${keyLabel(key)}`;
        }
      }
    }
  }
  return hints;
}

// The bar and PR toolbar have room for one binding per action. Use
// exactly the same precedence as the guide, including explicit unbinds.
// Only key labels leave the router, never command names or arguments.
export function navigationKeys(config: Config, field: Field, world: World) {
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
  const agents = field.block === "agents";
  const terminalAction = !agents || !!world.selectedAgent;
  const pick = agents && !world.selectedAgentRow ? "" : primary("pick");
  const left = primary("left"),
    right = primary("right");
  return {
    resizePane: resize("left", "down", "up", "right"),
    resizeSidebar: resize("left", "right"),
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
    activateLast: end && pick ? `${end} ${pick}` : "",
    visual: terminalAction ? button("visual") : "",
    skip: button("skip"),
    close: terminalAction ? button("close") : "",
    create: button("create"),
    edit: button("edit"),
    previous: pr("previous-file"),
    next: pr("next-file"),
    before: pr("previous-hunk"),
    after: pr("next-hunk"),
    files: pr("browse-files"),
    review: pr("review"),
    merge: pr("merge-options"),
    comment: pr("comment"),
    back: pr("back"),
  };
}

export function guide(
  model: Model & { config: Config },
  field: Field | null,
  target: Target | null,
  world: World,
  list: Config,
  terminal: Config,
  header?: ReturnType<typeof spaceHeader>,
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
        if (!horizontal || kind === "tab" || kind === "pane") {
          sessions(path.join(" "), `Extend to the ${item.run === "whistle.first" ? "first" : "last"} ${kind}`);
        }
      }
    }
  };
  navigation(list.map);
  const activateLast = last.length && pick ? `${last.join(" / ")} ${pick}` : "";
  sessions(action("skip"), `Skip or restore the current ${kind}`);
  if (!model.visual || hasSelection(model.visual)) {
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

  const spaces = group("Spaces · Session rows", here("session"));
  spaces(action("visual"), "Select sessions across visible Spaces");
  spaces(pick, "Focus this session's terminal");
  spaces(action("create"), "New session");
  spaces(action("edit"), "Edit session");
  spaces(action("rename"), "Rename session");
  spaces(action("close"), "Review closing this session");

  const pane = group("Panes", here("pane"));
  pane(own("type"), "Type in the terminal");
  pane(action("visual"), "Select visible panes in split order");
  pane(action("create"), "Split right");
  pane(action("close"), "Close pane");

  const agents = group("Agents", here("agents"));
  agents(action("visual"), "Select visible agents and helpers");
  agents(action("fold", "expand"), "Toggle / expand helpers");
  agents(pick, "Focus agent or peek at a helper");
  agents(action("create"), "Start agent");
  agents(action("rename"), "Rename agent");
  agents(action("close"), "Review and close agent");

  const tabs = group("Tabs", here("tab"));
  tabs(action("visual"), "Select tabs in this session");
  tabs(horizontal, "Previous / next tab");
  tabs(action("create"), "New tab");
  tabs(action("close"), "Close tab");

  const tool = group("Utilities · Strip, frame and contents", here("frame", "utilities") || (here("utility") && !inPR));
  tool(pick, "Toggle from strip · enter frame · activate row");
  tool(own("type"), "Edit the selected input inside a utility");
  tool(cancel, "Back one level");
  tool(action("close"), "Close the selected open utility");

  const resize = group("Resize · Panes and sidebar", resizing);
  resize(resizeKeys(config, "left", "right").join(" / "), "Move a vertical divider or resize the sidebar");
  resize(resizeKeys(config, "down", "up").join(" / "), "Move a horizontal pane divider");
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
