import type { Context, Element } from "gpui-kit";
import type { Theme, Click, Terminal } from "../../frontend.js";
import type { Status, AgentInfo, Program, PaneInfo } from "herdr";
import { div, image, svg } from "gpui-kit";
import { h_flex } from "gpui-base";
import { agents, terminals, panes, focused, spaces, hc, run, shared, setShared, setAgentOrder, window } from "herdr";
import { fieldOutline } from "./field-outline.js";
import { selectedRows, VISUAL_ACCENT, VISUAL_BACKGROUND, VISUAL_SECONDARY } from "./visual-lines.js";
import { announce, isActive, move, toTerminal } from "./keynav.js";

interface Options {
  selectionField?: string;
}
interface Caption {
  detail: string | null;
  key: string;
}
type Agent = AgentInfo & { displayName?: string };
interface Child {
  terminal: Terminal;
  status: Status;
  lines: Array<string>;
}
interface Item {
  agent: Agent;
  state: Status | null;
}
interface Group {
  id: string;
  label: string;
  members: Array<Item>;
  state?: Status | null;
}
type Outline = ReturnType<typeof fieldOutline>;
interface Row {
  id: string;
  terminal?: string;
  toggle?: false | (() => void);
  open?: () => boolean;
  standsFor?: Array<string>;
  draw(outline: Outline, activate: Click): Element;
  children?: Array<Row>;
}

const rank = { blocked: 4, done: 3, working: 2, idle: 1 };
const urgency = (status: Status | null) => (status ? (rank[status] ?? 0) : 0);
const sections = { blocked: "Needs you", done: "Done", working: "Working", idle: "Idle" };
export const groupedBySpace = () => shared("agents.sort") === "grouped";

// Keep the same title rules as the shipped Agents list.
const clean = (s: string | null | undefined) =>
  (s ?? "")
    .replace(
      /^(?:\[ [!.] \] |[✋⏳]\uFE0F?(?=\s)|(?!(?:\p{Emoji}\uFE0F|[#*]\u20E3))[^\p{L}\p{N}\p{Ps}\p{Pi}\p{Emoji_Presentation}])+/u,
      "",
    )
    .trim();

// Pi supplies “π - task - session” or just “π - session”. The icon and session are already visible.
function caption(text: string, a: AgentInfo) {
  const session = a.space_name?.trim().toLowerCase();
  const harness = [a.program?.name, a.program?.key, a.app].map((s) => s?.toLowerCase());
  if (harness.includes("pi")) {
    harness.push("π");
  }
  const parts = text.trim().split(" - ");
  if (harness.includes(parts[0].toLowerCase())) {
    parts.shift();
    if (parts.at(-1)?.toLowerCase() === session) {
      parts.pop();
    }
  }
  const label = parts.join(" - ");
  return label.toLowerCase() === session ? "" : label;
}

function labelsFor(list: Array<Agent>) {
  const leads = new Map<string, PaneInfo>();
  for (const pane of panes()) {
    if (!pane.terminal) {
      continue;
    }
    const lead = leads.get(pane.tab);
    if (!lead || (!lead.program?.agent && (pane.program?.agent || (!lead.focused && pane.focused)))) {
      leads.set(pane.tab, pane);
    }
  }
  const tabs = new Map(
    spaces()
      .flatMap((s) => s.tabs)
      .map((tab) => [tab.id, tab]),
  );
  const counts = new Map<string, number>();
  for (const a of list) {
    counts.set(a.tab, (counts.get(a.tab) ?? 0) + 1);
  }
  const labels = new Map<string, Caption>();
  const seen = new Map<string, number>();
  for (const a of list) {
    const tab = tabs.get(a.tab);
    const many = counts.get(a.tab)! > 1;
    const lead: { program: Program; title: string; terminal?: string | null; address?: string } | undefined = many
      ? a
      : (leads.get(a.tab) ?? a);
    const live = caption(clean(lead?.title), a);
    const path = /^[~/]|^[A-Za-z]:\\/.test((lead?.title ?? "").replace(/^[^\p{L}\p{N}~/]+/u, ""));
    const telling =
      live &&
      live !== (lead?.terminal ?? lead?.address) &&
      !path &&
      !live.includes("@") &&
      live.toLowerCase() !== lead?.program?.key;
    // A deliberately named tab takes precedence even if we only display its name once.
    const named = tab?.named && (tab.name === a.space_name || caption(tab.name, a)) ? tab.name : null;
    const label = telling && (many || !named) ? live : named;
    const detail = a.displayName || (label === a.space_name ? null : label);
    const key = JSON.stringify([a.space_name, a.program?.icon || a.program?.key, detail]);
    seen.set(key, (seen.get(key) ?? 0) + 1);
    labels.set(a.address, { detail, key });
  }
  for (const [address, entry] of labels) {
    if (seen.get(entry.key)! > 1) {
      entry.detail = entry.detail ? `${entry.detail} · ${address}` : address;
    }
  }
  return labels;
}

const agentName = (terminal: Terminal) => terminal.labels?.["herdr.agent_name"];

function age(ms: number) {
  const minutes = Math.floor(ms / 60_000);
  if (minutes < 1) {
    return "<1m";
  }
  if (minutes < 60) {
    return `${minutes}m`;
  }
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? `${hours}h` : `${Math.floor(hours / 24)}d`;
}

function appIcon(program: Program | undefined, size: number, t: Theme) {
  if (!program?.icon) {
    return null;
  }
  return program.tint
    ? svg(program.icon).size(size).flex_none().text_color(t.foreground)
    : image(program.icon).size(size).flex_none();
}

function mark(t: Theme, status: Status | null, compact = false) {
  if (status === "blocked") {
    return h_flex()
      .h(18)
      .px(compact ? 4 : 6)
      .flex_none()
      .items_center()
      .justify_center()
      .rounded(5)
      .bg(`${t.blocked}26`)
      .text_color(t.blocked)
      .text_size(10.5)
      .font_semibold()
      .child(compact ? "!" : "Needs you");
  }
  const slot = h_flex().w(14).flex_none().items_center().justify_center();
  if (status === "working") {
    return slot.child(svg("mods/workspace-chrome/spinner.svg").size(12).text_color(t.working).spin(900));
  }
  const dot = div().size(7).rounded_full();
  if (status === "idle") {
    return slot.child(dot.border(1.5).border_color(t.idle ?? t.dim));
  }
  return status === "done" ? slot.child(dot.bg(t.done)) : slot;
}

// Agent address -> helpers folded (true) or shown (false), as the person last chose. Read fresh
// each time: several copies of this mod share the store, and none may write over another's click.
function helperChoices() {
  try {
    const value = JSON.parse(localStorage.getItem("helpers.folded") ?? "{}");
    return value && typeof value === "object" && !Array.isArray(value) ? value : {};
  } catch {
    return {};
  }
}
const saveHelperChoices = (choices: Record<string, boolean>) =>
  localStorage.setItem("helpers.folded", JSON.stringify(choices));

export class AgentList {
  declare persist: boolean;
  declare props: Options;
  declare topRows: Array<Row>;
  declare selectedAt: number;
  declare idleOpen: boolean;
  declare folded: Set<string>;
  declare pendingPins: Map<string, { pinned: boolean; accepted: boolean; visible: boolean }>;
  declare writingPins: Set<string>;
  declare restoringPins: Set<string>;
  declare changed: Record<string, { s?: string; status?: string; at: number }>;
  declare hovered: string | null;
  declare selected: string | null;
  declare field?: string;
  declare boundaryEntry?: string | null;

  constructor(cx: Context, persist: boolean, props: Options) {
    this.persist = persist;
    this.props = props;
    this.topRows = [];
    this.selectedAt = -1;
    this.idleOpen = localStorage.getItem("idle.open") === "true";
    this.folded = new Set();
    this.pendingPins = new Map();
    this.writingPins = new Set();
    this.restoringPins = new Set();
    try {
      this.changed = JSON.parse(localStorage.getItem("agents.changed") ?? "{}");
    } catch {
      this.changed = {};
    }
    if (!this.changed || typeof this.changed !== "object" || Array.isArray(this.changed)) {
      this.changed = {};
    }

    if (persist) {
      cx.timer.every(30_000, (cx) => {
        if (window()?.visible && agents().length) {
          cx.notify();
        }
      });
    }
  }

  restorePins(all: Array<Terminal>) {
    const stored = localStorage.getItem("agents.pendingPins");
    if (!stored) {
      return;
    }
    let pins: unknown;
    try {
      pins = JSON.parse(stored);
    } catch {
      return;
    }
    if (!Array.isArray(pins) || !pins.length) {
      return;
    }

    const live = new Map(
      all.filter((terminal) => terminal.state === "live").map((terminal) => [terminal.address, terminal]),
    );
    // The core's label is the confirmation, even if the write was sent earlier.
    const pending = pins.filter((address) => {
      if (typeof address !== "string" || !address) {
        return false;
      }
      const terminal = live.get(address);
      if (!terminal || terminal.labels?.["herdr.pinned"]) {
        this.restoringPins.delete(address);
        return !terminal;
      }
      if (!this.restoringPins.has(address)) {
        this.restoringPins.add(address);
        run("terminal.pin", { terminal: address, pinned: true });
      }
      return true;
    });
    if (pending.length !== pins.length) {
      localStorage.setItem("agents.pendingPins", JSON.stringify(pending));
    }
  }

  togglePin(agent: Agent, cx: Context) {
    const request = this.pendingPins.get(agent.address);
    this.writePin(agent.address, !(request?.visible ? request.pinned : agent.pinned), cx);
  }

  writePin(address: string, pinned: boolean, cx: Context) {
    const request = { pinned, accepted: false, visible: true };
    this.pendingPins.set(address, request);
    this.hovered = null;
    cx.notify();
    // The feedback can expire while an older request still holds up this one.
    cx.timer.after(4000, (cx) => {
      if (this.pendingPins.get(address) !== request) {
        return;
      }
      request.visible = false;
      if (request.accepted) {
        this.pendingPins.delete(address);
      }
      cx.notify();
    });

    // Use the same core label as terminal.pin, with a result we can check.
    // Serialize clicks on one row so a slow pin cannot overwrite a newer unpin.
    if (this.writingPins.has(address)) {
      return;
    }
    this.writingPins.add(address);
    cx.spawn(async (cx) => {
      try {
        for (let next = this.pendingPins.get(address); next; next = this.pendingPins.get(address)) {
          let accepted = false;
          try {
            const result = await hc(["label", address, `herdr.pinned=${next.pinned ? "1" : ""}`]);
            accepted = result.code === 0;
          } catch {}
          if (this.pendingPins.get(address) !== next) {
            continue;
          }
          if (accepted && next.visible) {
            next.accepted = true;
          } else {
            this.pendingPins.delete(address);
          }
          cx.notify();
          break;
        }
      } finally {
        this.writingPins.delete(address);
      }
    });
  }

  track(list: Array<AgentInfo>, now: number) {
    let dirty = false;
    for (const a of list) {
      const status = a.status === "done" ? "idle" : a.status;
      const previous = this.changed[a.address];
      if ((previous?.s ?? previous?.status) === status) {
        continue;
      }
      this.changed[a.address] = { s: status, at: now };
      dirty = true;
    }
    if (!dirty) {
      return;
    }
    const addresses = new Set(list.map((a) => a.address));
    for (const [address, entry] of Object.entries(this.changed)) {
      if (!addresses.has(address) && now - entry.at > 30 * 86_400_000) {
        delete this.changed[address];
      }
    }
    // A fold outlives its agent only as long as the agent's age record does.
    if (this.persist) {
      const choices = helperChoices();
      const stale = Object.keys(choices).filter((a) => !addresses.has(a) && !(a in this.changed));
      if (stale.length) {
        for (const a of stale) {
          delete choices[a];
        }
        saveHelperChoices(choices);
      }
    }
    if (this.persist) {
      localStorage.setItem("agents.changed", JSON.stringify(this.changed));
    }
  }

  row(
    t: Theme,
    a: Agent,
    { detail }: Caption,
    members: Array<Child>,
    now: number,
    byPriority: boolean,
    folded: boolean,
    toggle: Click | false,
    activate: Click,
  ) {
    const duration = age(now - this.changed[a.address].at);
    const machine = a.address.includes("/") ? a.address.split("/")[0] : null;
    const pic = appIcon(a.program, 15, t);
    const full = byPriority || a.pinned;
    const title = (full && a.space_name) || detail || a.space_name || a.address;
    const helperStatus = members.reduce<Status | null>(
      (top, kid) => (urgency(kid.status) > urgency(top) ? kid.status : top),
      null,
    );
    // Match the session content inset (8 + 29). Keep disclosure in the gutter.
    return h_flex()
      .id(`agent-${a.address}`)
      .relative()
      .h(30)
      .pl(37)
      .pr(8)
      .gap(7)
      .rounded(7)
      .flex_none()
      .items_center()
      .when(a.focused, (el) => el.bg(t.selected))
      .hover((s) => s.bg(t.hover))
      .cursor_pointer()
      .tooltip([a.space_name, detail, machine].filter(Boolean).join(" · "))
      .on_hover((over, cx) => {
        if (over) {
          this.hovered = a.address;
        } else if (this.hovered === a.address) {
          this.hovered = null;
        }
        cx.notify();
      })
      .on_click(activate)
      .when(Boolean(toggle), (el) =>
        el.child(
          h_flex()
            .id(`helper-fold-${a.address}`)
            .absolute()
            .left(13)
            .top(6)
            .items_center()
            .text_color(t.dim)
            .h(18)
            .px(3)
            .rounded(4)
            .cursor_pointer()
            .hover((s) => s.bg(t.hover).text_color(t.foreground))
            .on_click(toggle as Click)
            .tooltip(folded ? "Show helpers" : "Hide helpers")
            .child(svg(`mods/workspace-chrome/chevron-${folded ? "right" : "down"}.svg`).size(11)),
        ),
      )
      .when(Boolean(pic), (el) =>
        el.child(
          div()
            .id(`agent-icon-${a.address}`)
            .flex_none()
            .child(pic!)
            .when(Boolean(toggle), (icon) => icon.on_click(toggle as Click)),
        ),
      )
      .child(
        h_flex()
          .flex_1()
          .min_w(0)
          .items_center()
          .gap(5)
          .child(
            div()
              .min_w(0)
              .max_w(full && detail ? 112 : 200)
              .truncate()
              .text_color(a.status === "idle" && !a.focused ? t.muted : t.foreground)
              .child(title),
          )
          .when(full && Boolean(a.space_name && detail), (el) =>
            el.child(div().flex_1().min_w(0).truncate().text_color(t.dim).child(`· ${detail}`)),
          ),
      )
      .when(folded, (el) =>
        el.child(
          div()
            .id(`helper-count-${a.address}`)
            .flex_none()
            .text_size(11.5)
            .text_color(t[String(helperStatus)] ?? t.dim)
            .tooltip("Show helpers")
            .on_click(toggle as Click)
            .child(String(members.length)),
        ),
      )
      .when(Boolean(machine), (el) => el.child(div().text_size(10).text_color(t.dim).child(machine!)))
      .when(this.hovered === a.address, (el) =>
        el.child(
          div()
            .id(`pin-${a.address}`)
            .p(2)
            .rounded(4)
            .flex_none()
            .text_color(t.dim)
            .cursor_pointer()
            .hover((s) => s.bg(t.hover).text_color(t.foreground))
            .tooltip(a.pinned ? "Unpin" : "Pin to the top")
            .on_click((_e, cx) => {
              cx.stop_propagation();
              this.togglePin(a, cx);
            })
            .child(svg(`mods/workspace-chrome/${a.pinned ? "pin-off" : "pin"}.svg`).size(13)),
        ),
      )
      .when(this.hovered !== a.address, (el) =>
        el.child(div().flex_none().text_size(11.5).text_color(t.dim).child(duration)),
      )
      .child(mark(t, a.status, byPriority && !a.pinned));
  }

  subRow(
    t: Theme,
    parent: string,
    { terminal: k, status, lines }: Child,
    shown: string | null | undefined,
    byPriority: boolean,
    activate: Click,
  ) {
    const pic = appIcon(k.program, 14, t);
    return h_flex()
      .id(`helper-${parent}-${k.address}`)
      .h(26)
      .pl(44)
      .pr(8)
      .rounded(7)
      .flex_none()
      .items_center()
      .when(k.address === shown, (el) => el.bg(t.selected))
      .hover((s) => s.bg(t.hover))
      .cursor_pointer()
      .on_click(activate)
      .children(
        lines.map((line) =>
          div()
            .self_start()
            .mt(-4)
            .w(9)
            .h(17)
            .mr(4)
            .flex_none()
            .when(Boolean(line), (el) => el.border_l(1.5).border_color(t.input))
            .when(line === "└" || line === "├", (el) => el.border_b(1.5).rounded_bl(6)),
        ),
      )
      .when(Boolean(pic), (el) => el.child(div().mr(8).child(pic!)))
      .child(
        div()
          .flex_1()
          .min_w(0)
          .truncate()
          .text_color(k.address === shown ? t.foreground : t.muted)
          .child(agentName(k) || k.name || k.template || k.program?.name || k.address),
      )
      .child(mark(t, status, byPriority));
  }

  // A motion can arrive before redraw. Use the current section and helper folds for both.
  visibleRows(rows = this.topRows): Array<Row> {
    return rows.flatMap((row) => (row.open?.() ? [row, ...this.visibleRows(row.children)] : [row]));
  }

  shownRow(rows: Array<Row>) {
    const shown = focused()?.agent;
    return shown
      ? (rows.find((row) => row.terminal === shown) ?? rows.find((row) => row.standsFor?.includes(shown)))
      : undefined;
  }

  select(row: Row | null | undefined) {
    this.selected = row?.id ?? null;
    if (!this.persist || this.props?.selectionField !== "agents") {
      return;
    }
    // A second key can arrive before paint. Publish the exact row for
    // activation and folds, and the Core address only for terminal actions.
    const terminal = row?.terminal ?? null;
    if (shared("nix-whistle.selected-agent") !== terminal) {
      setShared("nix-whistle.selected-agent", terminal);
    }
    if (shared("nix-whistle.selected-agent-row") !== this.selected) {
      setShared("nix-whistle.selected-agent-row", this.selected);
    }
  }

  cursor(rows: Array<Row>) {
    if (!this.field || !isActive(this.field)) {
      this.select(null);
      this.boundaryEntry = null;
      return -1;
    }
    const current = rows.find((row) => row.id === this.selected) ?? this.shownRow(rows) ?? rows[0];
    this.select(current);
    return rows.indexOf(current);
  }

  fold(row: Row, cx: Context) {
    this.boundaryEntry = null;
    this.select(row);
    (row.toggle as () => void)();
    cx.notify();
  }

  rowActions(row: Row | undefined) {
    const terminal = row?.terminal;
    if (!terminal) {
      return row?.toggle ? { open: { fold: true as const } } : {};
    }
    // agents() lists status reporters. A helper without a report can
    // have been docked or parked since the last paint.
    if (!terminals().some((t) => t.address === terminal && t.state === "live")) {
      return {};
    }
    const docked = panes().some((p) => p.terminal === terminal);
    return {
      open: { run: docked ? "pane.focus" : "terminal.peek", args: { terminal }, enter: docked },
      rename: { run: "agent.rename", args: { terminal } },
      close: { run: "terminal.kill", args: { terminal, include_placed: true, confirmed: false } },
    };
  }

  activate(row: Row, cx: Context, keyboard = false) {
    const { open } = this.rowActions(row);
    if (!open) {
      return;
    }
    if (open.fold) {
      return this.fold(row, cx);
    }
    this.boundaryEntry = null;
    this.select(row);
    run(open.run, open.args);
    if (keyboard && open.enter) {
      toTerminal(this.field!);
    }
    cx.notify();
  }

  navigate(command: string, cx: Context) {
    if (!this.field || !isActive(this.field)) {
      return;
    }
    const rows = this.visibleRows();
    // Check pinned actions before cursor() can fall back to a different
    // row. Keep bare keynav commands working for existing drivers.
    const pinned = /^(keynav-(?:pick|toggle-fold|expand)):(.+)$/.exec(command);
    if (pinned) {
      if (pinned[2] !== encodeURIComponent(this.selected!) || !rows.some((row) => row.id === this.selected)) {
        return;
      }
      command = pinned[1];
    }
    // A personal command can omit the address. Managed actions always pin
    // it so a disappearing helper cannot redirect a close to its parent.
    const request = /^(close|rename)-agent(?::(.+))?$/.exec(command);
    if (request) {
      const row = rows.find((row) => row.id === this.selected);
      if (request[2] && request[2] !== encodeURIComponent(String(row?.terminal))) {
        return;
      }
      const action = this.rowActions(row)[request[1] as "close" | "rename"];
      if (action) {
        run(action.run, action.args);
      }
      return;
    }
    const managed = this.props?.selectionField === "agents" && shared("whistle")?.sticky;
    if (managed && command === "keynav-enter-from-spaces") {
      const first = rows.find((row) => row.terminal) ?? rows[0];
      this.select(this.shownRow(rows) ?? first);
      // Only a landing on the first agent can reverse straight back past its header.
      this.boundaryEntry = this.selected === first?.id ? this.selected : null;
      cx.notify();
      return;
    }
    const fold = managed && (command === "keynav-toggle-fold" || command === "keynav-expand");
    const edge = managed && (command === "keynav-first" || command === "keynav-last");
    const motion = edge || fold ? command : move(command);
    if (!motion) {
      return;
    }
    const index = this.cursor(rows);
    if (index < 0) {
      return;
    }
    const row = rows[index];
    if (fold) {
      if (row.toggle && (command === "keynav-toggle-fold" || !row.open!())) {
        this.fold(row, cx);
      }
    } else if (motion === "pick" || (motion === "right" && row.terminal)) {
      this.activate(row, cx, true);
    } else if (edge || motion === "up" || motion === "down") {
      if (managed && motion === "up" && (index === 0 || row.id === this.boundaryEntry)) {
        run("nix-whistle.agents-up");
        return;
      }
      const next = edge ? rows.at(command === "keynav-first" ? 0 : -1) : rows[index + (motion === "up" ? -1 : 1)];
      if (!next) {
        return;
      }
      this.boundaryEntry = null;
      this.select(next);
      if (this.rowActions(next).open?.enter) {
        run("agent.focus", { terminal: next.terminal });
      }
      cx.notify();
    }
  }

  rows(t: Theme, rail: boolean) {
    if (this.persist && this.props?.selectionField) {
      this.field = announce("sheet-side", this.props, "Agents");
    }
    const all = terminals();
    if (this.persist) {
      this.restorePins(all);
    }
    const names = new Map(all.filter(agentName).map((t) => [t.address, agentName(t)]));
    const list = agents().map((agent: Agent) => {
      const displayName = names.get(agent.address);
      if (displayName) {
        agent = { ...agent, displayName };
      }
      const request = this.pendingPins.get(agent.address);
      if (!request?.visible) {
        return agent;
      }
      if (request.accepted && agent.pinned === request.pinned) {
        this.pendingPins.delete(agent.address);
        return agent;
      }
      return { ...agent, pinned: request.pinned };
    });
    const listed = new Map(list.map((a) => [a.address, a.status]));
    const families = new Map<string, Array<Terminal>>();
    for (const k of all) {
      if (!k.parent || k.state !== "live") {
        continue;
      }
      if (!families.has(k.parent)) {
        families.set(k.parent, []);
      }
      families.get(k.parent)!.push(k);
    }
    const tree = (parent: string, lead: Array<string> = []): Array<Child> => {
      const members = families.get(parent) ?? [];
      return members.flatMap((k, i) => {
        const last = i === members.length - 1;
        const status =
          listed.get(k.address) ?? (k.status === "error" ? "blocked" : k.status === "done" ? "idle" : k.status);
        return [
          { terminal: k, status, lines: [...lead, last ? "└" : "├"] },
          ...tree(k.address, [...lead, last ? "" : "│"]),
        ];
      });
    };
    const helpers = new Map(list.map((a) => [a.address, tree(a.address)]));
    const nested = new Set([...helpers.values()].flatMap((ks) => ks.map((k) => k.terminal.address)));
    const status = (a: Agent) =>
      [
        a.status,
        ...helpers.get(a.address)!.map((k) => (k.status === "done" ? "idle" : k.status)),
      ].reduce<Status | null>((top, next) => (urgency(next) > urgency(top) ? next : top), null);
    const now = Date.now();
    this.track(list, now);
    const top = list
      .filter((a) => rail || a.pinned || !nested.has(a.address))
      .map((a) => ({ agent: a, state: status(a) }));
    const byPriority = !groupedBySpace();
    if (byPriority) {
      top.sort(
        (a, b) =>
          urgency(b.state) - urgency(a.state) ||
          this.changed[b.agent.address].at - this.changed[a.agent.address].at ||
          b.agent.seq - a.agent.seq,
      );
    }
    const pinned = top.filter((item) => item.agent.pinned);
    const rest = top.filter((item) => !item.agent.pinned);

    const ordered = [...pinned, ...rest];
    setAgentOrder(ordered.map(({ agent }) => agent.address));
    // The same row records drive both drawing and keyboard order. The compact
    // rail has only agent cells, with no headers or helper rows.
    if (rail) {
      this.topRows = ordered.map(({ agent: a }, i) => ({
        id: `agent-${a.address}`,
        terminal: a.address,
        standsFor: helpers.get(a.address)!.map((k) => k.terminal.address),
        draw: (outline: Outline, activate: Click) =>
          h_flex()
            .flex_none()
            .justify_center()
            .child(
              outline(
                h_flex()
                  .id(`agent-${a.address}`)
                  .w(36)
                  .h(26)
                  .px(1)
                  .gap(3)
                  .rounded(6)
                  .flex_none()
                  .items_center()
                  .when(a.focused, (el) => el.bg(t.selected))
                  .hover((s) => s.bg(t.hover))
                  .tooltip(`${a.space_name} · ${a.displayName || a.tab_name}`)
                  .on_click(activate)
                  .child(
                    h_flex()
                      .flex_1()
                      .min_w(0)
                      .justify_end()
                      .child(
                        appIcon(a.program, 15, t) ??
                          div()
                            .text_color(a.focused ? t.foreground : t.muted)
                            .child(String(i + 1)),
                      ),
                  )
                  .child(mark(t, a.status, true)),
                `agent-${a.address}`,
                6,
              ),
            ),
      }));
    } else {
      this.topRows = this.sections(t, pinned, rest, helpers, now, byPriority);
    }
    const rows = this.visibleRows();
    this.selectedAt = this.cursor(rows);
    const managed = this.persist && this.props?.selectionField === "agents";
    if (managed) {
      // A pinned helper can also be visible under its parent. Close it once.
      const ids = [...new Set(rows.flatMap((row) => (row.terminal ? [row.terminal] : [])))];
      const previous = shared("nix-whistle.visible-agents");
      if (previous?.length !== ids.length || ids.some((id, i) => previous[i] !== id)) {
        setShared("nix-whistle.visible-agents", ids);
      }
      const hasRows = rows.length > 0;
      if (shared("nix-whistle.agent-rows") !== hasRows) {
        setShared("nix-whistle.agent-rows", hasRows);
      }
    }
    const selection = managed ? shared("whistle")?.visual : undefined;
    const visual = selection?.kind === "agent" ? selection : undefined;
    if (visual) {
      this.selectedAt = rows.findIndex((row) => row.terminal === visual.rows[visual.cursor]);
    }
    const marked = visual && new Set(selectedRows(visual));
    const outline = fieldOutline(this.props?.selectionField, rows[this.selectedAt]?.id, visual && VISUAL_ACCENT);
    return rows.map((row) =>
      row.draw(
        (el, id, radius) => {
          const included = row.terminal && marked?.has(row.terminal);
          if (included) {
            el.bg(VISUAL_BACKGROUND);
          }
          return outline(el, id, radius, included ? VISUAL_SECONDARY : undefined);
        },
        (_e, cx) => this.activate(row, cx),
      ),
    );
  }

  sections(
    t: Theme,
    pinned: Array<Item>,
    rest: Array<Item>,
    helpers: Map<string, Array<Child>>,
    now: number,
    byPriority: boolean,
  ) {
    const titles = labelsFor([...pinned, ...rest].map(({ agent }) => agent));
    const groups: Array<Group> = pinned.length ? [{ id: "pinned", label: "Pinned", members: pinned }] : [];
    for (const item of rest) {
      const { agent, state } = item;
      const section = state ?? "idle";
      const id = byPriority ? `status-${section}` : `space-${agent.space}`;
      if (groups.at(-1)?.id === id) {
        groups.at(-1)!.members.push(item);
      } else {
        groups.push({
          id,
          label: byPriority ? sections[section] : agent.space_name,
          members: [item],
          state: byPriority ? section : null,
        });
      }
    }
    const choices = helperChoices();
    const shown = focused()?.agent;
    return groups.map(({ id, label, members, state }) => {
      const idle = state === "idle";
      const open = () => (idle ? this.idleOpen : !this.folded.has(id));
      const toggle = () => {
        if (idle) {
          this.idleOpen = !this.idleOpen;
          if (this.persist) {
            localStorage.setItem("idle.open", String(this.idleOpen));
          }
        } else if (open()) {
          this.folded.add(id);
        } else {
          this.folded.delete(id);
        }
      };
      const headerId = `agent-section-${id}`;
      const top = members.reduce<Status | null>(
        (top, { agent }) => (urgency(agent.status) > urgency(top) ? agent.status : top),
        null,
      );
      return {
        id: headerId,
        open,
        toggle,
        get standsFor() {
          return open()
            ? []
            : members.flatMap(({ agent }) => [
                agent.address,
                ...helpers.get(agent.address)!.map((k) => k.terminal.address),
              ]);
        },
        draw: (outline: Outline, activate: Click) => {
          const expanded = open();
          return outline(
            h_flex()
              .id(headerId)
              .mt(4)
              .h(26)
              .px(8)
              .gap(7)
              .flex_none()
              .items_center()
              .text_size(11.5)
              .text_color(idle ? t.muted : (t[String(state)] ?? t.dim))
              .child(
                svg(`mods/workspace-chrome/chevron-${expanded ? "down" : "right"}.svg`)
                  .size(11)
                  .flex_none()
                  .text_color(t.dim),
              )
              .child(div().font_medium().min_w(0).truncate().child(label))
              .when(byPriority || !expanded, (el) => el.child(div().text_color(t.dim).child(String(members.length))))
              .rounded(7)
              .hover((s) => s.bg(t.hover))
              .cursor_pointer()
              .on_click(activate)
              .child(div().flex_1())
              .when(!expanded && !byPriority && top && top !== "idle", (el) => el.child(mark(t, top, true))),
            headerId,
            7,
          );
        },
        children: members.map(({ agent: a }) => {
          const kids = helpers.get(a.address)!;
          // A helper that needs you always shows, without changing the saved choice.
          const canFold = kids.length > 0 && !kids.some((k) => k.status === "blocked");
          let folded = canFold && (choices[a.address] ?? false);
          const key = `agent-${a.address}`;
          const toggle = () => {
            folded = !folded;
            saveHelperChoices({ ...helperChoices(), [a.address]: folded });
          };
          const click = (_e: unknown, cx: Context) => {
            cx.stop_propagation();
            this.fold(row, cx);
          };
          const row: Row = {
            id: key,
            terminal: a.address,
            open: () => kids.length > 0 && !folded,
            toggle: canFold && toggle,
            get standsFor() {
              return folded ? kids.map((k) => k.terminal.address) : [];
            },
            draw: (outline: Outline, activate: Click) =>
              outline(
                this.row(t, a, titles.get(a.address)!, kids, now, byPriority, folded, canFold && click, activate),
                key,
                7,
              ),
            children: kids.map((k) => {
              const terminal = k.terminal.address;
              const key = `helper-${a.address}-${terminal}`;
              return {
                id: key,
                terminal,
                draw: (outline: Outline, activate: Click) =>
                  outline(this.subRow(t, a.address, k, shown, byPriority, activate), key, 7),
              };
            }),
          };
          return row;
        }),
      };
    });
  }
}
