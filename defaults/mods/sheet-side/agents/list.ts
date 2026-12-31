import { lineTarget } from "../shared/input/focus.js";
import { sameOrder } from "../shared/input/selection.js";
import { AgentPins } from "./pins.js";
import { AgentHistory, helperChoices, setHelperFold } from "./history.js";
import { agentGroups, urgency } from "./roster.js";
import type { Agent, Child, Group } from "./roster.js";
import { programIcon } from "../shared/appearance/program-icon.js";
import { agentLabels } from "../shared/desktop/agent-labels.js";
import type { Context, Element } from "gpui-kit";
import type { Theme, Click, Terminal } from "../../../frontend.js";
import type { Status } from "herdr";
import { div, svg } from "gpui-kit";
import { h_flex } from "gpui-base";
import { agents, terminals, panes, focused, spaces, run, shared, setShared, setAgentOrder, window } from "herdr";
import { fieldOutline } from "../shared/input/field-outline.js";
import { selectedRows, VISUAL_ACCENT, VISUAL_BACKGROUND, VISUAL_SECONDARY } from "../shared/input/visual-lines.js";
import { announce, isActive, move, toTerminal } from "../shared/whistle/navigation.js";

interface Options {
  selectionField?: string;
}
type Outline = ReturnType<typeof fieldOutline>;
interface Row {
  id: string;
  terminal?: string;
  toggle?(): void;
  open?: () => boolean;
  standsFor?: Array<string>;
  draw(outline: Outline, activate: Click): Element;
  children?: Array<Row>;
}

export const groupedBySpace = () => shared("agents.sort") === "grouped";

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

export class AgentList {
  declare persist: boolean;
  declare props: Options;
  declare topRows: Array<Row>;
  declare selectedAt: number;
  declare idleOpen: boolean;
  declare folded: Set<string>;
  readonly pins = new AgentPins();
  readonly history = new AgentHistory();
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
    if (persist) {
      cx.timer.every(30_000, (cx) => {
        if (window()?.visible && agents().length) {
          cx.notify();
        }
      });
    }
  }

  row(
    t: Theme,
    a: Agent,
    detail: string | null | undefined,
    members: Array<Child>,
    elapsed: number,
    byPriority: boolean,
    folded: boolean,
    toggle: Click | false,
    activate: Click,
  ) {
    const duration = age(elapsed);
    const machine = a.address.includes("/") ? a.address.split("/")[0] : null;
    const pic = programIcon(a.program, 15, t.foreground);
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
      .map((el) =>
        toggle
          ? el.child(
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
                .on_click(toggle)
                .tooltip(folded ? "Show helpers" : "Hide helpers")
                .child(svg(`mods/workspace-chrome/chevron-${folded ? "right" : "down"}.svg`).size(11)),
            )
          : el,
      )
      .map((el) =>
        pic
          ? el.child(
              div()
                .id(`agent-icon-${a.address}`)
                .flex_none()
                .child(pic)
                .map((icon) => (toggle ? icon.on_click(toggle) : icon)),
            )
          : el,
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
      .map((el) =>
        folded && toggle
          ? el.child(
              div()
                .id(`helper-count-${a.address}`)
                .flex_none()
                .text_size(11.5)
                .text_color(helperStatus ? (t[helperStatus] ?? t.dim) : t.dim)
                .tooltip("Show helpers")
                .on_click(toggle)
                .child(String(members.length)),
            )
          : el,
      )
      .children(machine ? [div().text_size(10).text_color(t.dim).child(machine)] : [])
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
              this.hovered = null;
              this.pins.toggle(a, cx);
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
    const pic = programIcon(k.program, 14, t.foreground);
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
      .children(pic ? [div().mr(8).child(pic)] : [])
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
    return rows.flatMap((row) => (row.open?.() ? [row, ...this.visibleRows(row.children ?? [])] : [row]));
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
    row.toggle?.();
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
    if (keyboard && open.enter && this.field) {
      toTerminal(this.field);
    }
    cx.notify();
  }

  navigate(command: string, cx: Context) {
    if (!this.field || !isActive(this.field)) {
      return;
    }
    const rows = this.visibleRows();
    // Pin the action before cursor() can fall back to a different row.
    const pinned = /^(keynav-(?:pick|toggle-fold|expand)):(.+)$/.exec(command);
    if (pinned) {
      if (
        !this.selected ||
        pinned[2] !== encodeURIComponent(this.selected) ||
        !rows.some((row) => row.id === this.selected)
      ) {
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
      const action = this.rowActions(row)[request[1] === "close" ? "close" : "rename"];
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
      if (row.toggle && (command === "keynav-toggle-fold" || !row.open?.())) {
        this.fold(row, cx);
      }
    } else if (motion === "pick" || (motion === "right" && row.terminal)) {
      this.activate(row, cx, true);
    } else if (edge || motion === "up" || motion === "down") {
      if (managed && motion === "up" && (index === 0 || row.id === this.boundaryEntry)) {
        run("nix-whistle.agents-up");
        return;
      }
      const next = lineTarget(rows, index, edge ? command.slice("keynav-".length) : motion);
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
      this.pins.restore(all);
    }
    const names = new Map(all.map((t) => [t.address, agentName(t)]));
    const list = agents().map((agent) => {
      const displayName = names.get(agent.address);
      return this.pins.visible(displayName ? { ...agent, displayName } : agent);
    });
    const now = Date.now();
    this.history.track(list, now, this.persist);
    const byPriority = !groupedBySpace();
    const groups = agentGroups(list, all, this.history.changes, byPriority, rail);
    const ordered = groups.flatMap((group) => group.members);
    setAgentOrder(ordered.map(({ agent }) => agent.address));
    // The same row records drive both drawing and keyboard order. The compact
    // rail has only agent cells, with no headers or helper rows.
    if (rail) {
      this.topRows = ordered.map(({ agent: a, children }, i) => ({
        id: `agent-${a.address}`,
        terminal: a.address,
        standsFor: children.map((k) => k.terminal.address),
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
                        programIcon(a.program, 15, t.foreground) ??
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
      this.topRows = this.sections(t, groups, now, byPriority);
    }
    const rows = this.visibleRows();
    this.selectedAt = this.cursor(rows);
    const managed = this.persist && this.props?.selectionField === "agents";
    if (managed) {
      // A pinned helper can also be visible under its parent. Close it once.
      const ids = [...new Set(rows.flatMap((row) => (row.terminal ? [row.terminal] : [])))];
      const previous = shared("nix-whistle.visible-agents");
      if (!sameOrder(ids, previous)) {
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

  sections(t: Theme, groups: Array<Group>, now: number, byPriority: boolean) {
    const titles = agentLabels(
      groups.flatMap((group) => group.members.map(({ agent }) => agent)),
      panes(),
      spaces().flatMap((s) => s.tabs),
    );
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
            : members.flatMap(({ agent, children }) => [agent.address, ...children.map((k) => k.terminal.address)]);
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
        children: members.map(({ agent: a, children: kids, changedAt }) => {
          // A helper that needs you always shows, without changing the saved choice.
          const canFold = kids.length > 0 && !kids.some((k) => k.status === "blocked");
          let folded = canFold && (choices.get(a.address) ?? false);
          const key = `agent-${a.address}`;
          const toggle = () => {
            folded = !folded;
            setHelperFold(a.address, folded);
          };
          const click = (_e: unknown, cx: Context) => {
            cx.stop_propagation();
            this.fold(row, cx);
          };
          const row: Row = {
            id: key,
            terminal: a.address,
            open: () => kids.length > 0 && !folded,
            toggle: canFold ? toggle : undefined,
            get standsFor() {
              return folded ? kids.map((k) => k.terminal.address) : [];
            },
            draw: (outline: Outline, activate: Click) =>
              outline(
                this.row(
                  t,
                  a,
                  titles.get(a.address)?.detail,
                  kids,
                  now - changedAt,
                  byPriority,
                  folded,
                  canFold && click,
                  activate,
                ),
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
