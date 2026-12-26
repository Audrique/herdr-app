import type { Context, AsyncContext, Element } from "gpui-kit";
import type { Theme, LayoutNode } from "../../frontend.js";
import type { Branch, Trigger, Agent, Run, Rule, Calendar } from "../../types/automations.js";
import type { ArchivePage, Brief } from "../../types/artifacts.js";

type Field = keyof typeof fields;
type Action = (cx: Context) => void;
interface Row {
  id: string;
  title?: string;
  action?: Action | null;
  tag?: string;
  note?: string | null;
  text?: string;
  draw?: (theme: Theme) => Element;
  input?: boolean;
  cycle?: (step: number) => void;
}
interface Frame {
  title: string;
  parent?: Page;
  busy?: boolean;
  error?: string | null;
  at: number;
  selection: ListSelection<Row>;
}
interface Form extends Frame {
  kind: "form";
  rule?: Rule;
  trigger?: Trigger & Partial<{ days: Array<number>; start: string; time: string; every: number; space: string }>;
  mode: Trigger["kind"];
  days: Array<number>;
  agent: Agent;
}
interface Archive extends Frame {
  kind: "archive";
  taskId?: string;
  data?: ArchivePage;
  dirty: boolean;
  loading?: boolean;
}
type Page = Frame &
  (
    | { kind: "list" }
    | Form
    | { kind: "days"; parent: Form }
    | { kind: "options"; parent: Form; key: "agent" | "mode"; values: Record<string, string> }
    | { kind: "detail"; id: string }
    | Archive
    | { kind: "brief"; report: Brief }
    | { kind: "delete"; rule: Rule }
    | { kind: "result"; text: string }
  );
type Work = (current: () => boolean | undefined, cx: AsyncContext) => Promise<Page | void>;

import { View, div, svg } from "gpui-kit";
import { h_flex, v_flex, Input, InputState, Textarea, TextareaState, ScrollHandle, Scrollbar } from "gpui-base";
import type { FolderWatch } from "herdr";
import { host } from "./automation-host.js";
import { runInfo, commandData } from "./run-info.js";
import { isObject } from "./json.js";
import { Utility } from "./utility.js";
import { dialogShortcut } from "./dialog-keys.js";
import { listIndex, ListSelection } from "./selection.js";
import { Rules, localRun } from "./rules.js";
import { describe, date, stamp, schedule, weekdays } from "./calendar.js";
import { discoverCheckout } from "./checkout.js";
import { listBriefs, readBrief } from "./archive.js";
import { briefRows, summaryLine } from "./brief-view.js";

const agents = { codex: "Codex", pi: "Pi", claude: "Claude Code", custom: "Custom command" };
const schedules = { days: "Every N days", weekly: "Days of the week", once: "Once" };
const fields = {
  name: ["Name", "e.g. Compare computer prices"],
  prompt: ["Instructions", "What should the agent do?"],
  every: ["Repeat every (days)", "1"],
  start: ["Start date", "YYYY-MM-DD"],
  time: ["Local time", "HH:MM"],
  cwd: ["Working folder", "Absolute local path"],
  command: ["Command and arguments", '["agent", "--print", "{prompt}"]'],
  model: ["Model", "Agent default"],
  effort: ["Reasoning effort", "Agent default"],
  stop: ["Stop when", "Optional instruction for the agent"],
};
const row = (id: string, title: string, action: Action | null, note?: string | null, tag?: string) => ({
  id,
  title,
  action,
  note,
  tag,
});
const field = (id: Field) => ({ id, title: fields[id][0], input: true });
const page = <K extends Page["kind"], P extends Page | undefined = undefined>(
  kind: K,
  title: string,
  parent?: P,
): Frame & { kind: K; parent: P } => ({ kind, title, parent: parent as P, at: 0, selection: new ListSelection<Row>() });

function visible(node: LayoutNode | undefined, id: string): boolean {
  if (!node || node.hidden) {
    return false;
  }
  if (node.type === "block") {
    return node.id === id && node.content?.mod === id;
  }
  const children = node.children ?? [];
  if (node.type === "stack") {
    return visible(children.find((c) => !c.hidden && c.id === node.active) ?? children.find((c) => !c.hidden), id);
  }
  return children.some((c) => visible(c, id));
}

// A focused layout block can report the active space but another
// terminal's cwd. Bind discovery to the session's own terminal pane.
function localCheckout() {
  const space = host.spaces().find((s) => s.active);
  const focus = host.focused();
  if (!space || space.machine || !focus?.pane || focus.shown || focus.space !== space.id) {
    return;
  }
  const pane = host.panes().find((p) => p.pane === focus.pane && p.tab === focus.tab);
  if (!pane?.terminal || pane.terminal.includes("/") || pane.terminal !== focus.terminal) {
    return;
  }
  const cwd = pane.cwd || space.folder;
  if (!cwd) {
    return;
  }
  return {
    space: space.id,
    cwd,
    key: JSON.stringify([space.id, pane.tab, pane.pane, pane.terminal, cwd, pane.branch]),
  };
}

function status(r: Rule) {
  if (r.active) {
    return "Running";
  }
  if (!r.enabled) {
    return "Paused";
  }
  if (r.error) {
    return "Check rule";
  }
  if (r.trigger.kind === "pr") {
    return host.spaces().some((s) => !s.machine && s.id === (r.trigger as Branch).space) ? "Watching" : "No session";
  }
  const { next, due } = schedule(r.trigger, r.since, r.last, Date.now());
  return due !== null ? "Due" : next === null ? "Complete" : "Enabled";
}

export class Panel extends View {
  declare id: string;
  declare tasks: boolean;
  declare nav: Utility;
  declare store: Rules;
  declare scroll: ScrollHandle;
  declare rules: Array<Rule>;
  declare inputs: Record<string, InputState | TextareaState>;
  declare page: Page;
  declare typing?: string | null;
  declare reading?: boolean;
  declare raw?: string | null;
  declare readError?: string | null;
  declare reveal?: boolean;
  declare watch?: FolderWatch;

  setup(id: string, cx: AsyncContext) {
    this.id = id;
    this.tasks = id === "tasks";
    this.nav = new Utility(id, cx, (key, cx) => this.move(key, cx));
    this.store = new Rules(host);
    this.scroll = ScrollHandle.new();
    this.rules = [];
    this.inputs = {};
    this.page = this.home();
    for (const [key, [, placeholder]] of Object.entries(id === "artifacts" ? {} : fields)) {
      const multiline = key === "prompt" || key === "command";
      const editor = multiline ? TextareaState.new({ placeholder, rows: 3 }) : InputState.new({ placeholder });
      this.inputs[key] = editor;
      editor.on("focus", (_e, cx) => {
        const at = this.page.selection.listIds?.indexOf(key);
        if (this.page.kind !== "form" || !(at! >= 0) || !this.shown()) {
          return;
        }
        this.page.at = at!;
        this.typing = key;
        this.nav.input(true);
        cx.notify();
      });
      editor.on("blur", (_e, cx) => {
        if (this.typing !== key) {
          return;
        }
        this.typing = null;
        this.nav.input(false);
        cx.notify();
      });
      if (!multiline) {
        (editor as InputState).on("submit", (_e, cx) => this.normal(cx));
      }
    }
    if (host.checking()) {
      return;
    }
    this.refresh(cx);
    cx.timer.every(500, (cx) => this.refresh(cx));
  }

  home(): Page {
    if (this.id === "artifacts") {
      return { ...page("archive", "Artifacts"), dirty: false };
    }
    return page("list", this.tasks ? "Scheduled Tasks" : "Automations");
  }

  shown() {
    return !host.checking() && host.window()?.visible && visible(host.layout(), this.id);
  }

  refresh(cx: Context) {
    if (!this.shown()) {
      this.stopWatch();
      if (this.typing) {
        this.typing = null;
        this.nav.input(false);
      }
      if (
        this.page.busy ||
        this.page.kind === "result" ||
        this.page.kind === "brief" ||
        (this.page.kind === "archive" && (this.page.parent || this.page.data || this.page.error || this.page.loading))
      ) {
        this.page = this.home();
      }
      return;
    }
    if (this.page.kind === "archive") {
      const p = this.page;
      if (p.dirty && !p.busy && !p.loading) {
        this.reload(p, cx, p.data?.offset ?? 0);
      }
      return;
    }
    if (this.reading || this.page.busy || !["list", "detail"].includes(this.page.kind)) {
      return;
    }
    const p = this.page;
    this.reading = true;
    cx.spawn(async (cx) => {
      try {
        const { rules, raw } = await this.store.read();
        if (p !== this.page || !this.shown()) {
          return;
        }
        if (raw !== this.raw || this.readError) {
          this.rules = rules;
          this.raw = raw;
          this.readError = null;
          cx.notify();
        }
      } catch (error) {
        this.readError = String(error);
        cx.notify();
      } finally {
        this.reading = false;
      }
    });
  }

  show(p: Page, cx: Context) {
    this.stopWatch();
    this.page = p;
    if (p.kind === "archive") {
      p.dirty = true;
      this.refresh(cx);
    }
    this.reveal = true;
    cx.notify();
  }

  stopWatch() {
    this.watch?.cancel();
    this.watch = undefined;
  }

  close() {
    this.stopWatch();
  }

  reload(p: Archive, cx: Context, offset: number) {
    if (p !== this.page || p.loading || p.busy || !this.shown()) {
      return;
    }
    this.stopWatch();
    p.loading = true;
    p.dirty = false;
    p.error = null;
    cx.spawn(async (cx) => {
      try {
        const data = await listBriefs(host, p.taskId, offset);
        if (p !== this.page || !this.shown()) {
          return;
        }
        if (!p.data || p.data.offset !== data.offset || !p.data.items.length) {
          p.at = 0;
          p.selection.resetList();
          this.reveal = true;
        }
        p.data = data;
        // Watch only the visible archive. A manual refresh is always available
        // if the platform cannot watch this checkout.
        cx.spawn(async () => {
          if (p !== this.page || !this.shown()) {
            return;
          }
          try {
            const watch = host.watchFolder(data.root);
            this.watch = watch;
            const paths = await watch;
            if (watch === this.watch && this.page === p && paths.length) {
              p.dirty = true;
            }
          } catch {
            /* Watch limits must not hide a readable archive. */
          }
        });
      } catch (error) {
        if (p === this.page) {
          p.error = String(error);
          p.data = undefined;
          p.selection.resetList();
          p.at = 0;
        }
      } finally {
        p.loading = false;
        cx.notify();
      }
    });
  }

  archiveRows(p: Archive): Array<Row> {
    const data = p.data;
    if (!data) {
      if (p.loading || p.dirty) {
        return [];
      }
      if (p.error) {
        return [row("retry", "Try again", (cx) => this.reload(p, cx, 0))];
      }
      // Selecting or restoring a utility alone must not start a helper.
      return [row("load", "Load Briefs", (cx) => this.reload(p, cx, 0), "All scheduled tasks in agent-artifacts")];
    }
    const rows: Array<Row> = data.items.map((item) => ({
      id: item.path,
      draw: (t) => summaryLine(t, item),
      action: (cx) =>
        this.request(cx, async () => ({
          ...page("brief", "Brief", p),
          report: await readBrief(host, item.path),
        })),
    }));
    const next = data.offset + data.items.length + data.skipped;
    if (next < data.total) {
      rows.push(row("older", "Older Briefs", (cx) => this.reload(p, cx, next)));
    }
    if (data.offset > 0) {
      rows.push(row("newer", "Newer Briefs", (cx) => this.reload(p, cx, Math.max(0, data.offset - data.pageSize))));
    }
    if (!data.total) {
      rows.push({ id: "empty", text: "No Briefs yet. Completed scheduled tasks will appear here." });
    }
    if (data.skipped) {
      rows.push({ id: "skipped", text: "Skipped " + data.skipped + " invalid or unreadable report(s) on this page." });
    }
    rows.push(row("refresh", "Refresh", (cx) => this.reload(p, cx, 0)));
    return rows;
  }

  normal(cx: Context) {
    const editor = this.inputs[this.typing!];
    this.typing = null;
    this.nav.normal();
    this.nav.restoreFocus(editor);
    cx.notify();
  }

  back(cx: Context) {
    if (this.page.busy) {
      return;
    }
    if (this.typing) {
      this.normal(cx);
    }
    if (this.page.parent) {
      this.show(this.page.parent, cx);
    } else {
      this.nav.back();
    }
  }

  request(cx: Context, work: Work) {
    const p = this.page;
    if (p.busy) {
      return;
    }
    p.busy = true;
    p.error = null;
    cx.notify();
    cx.spawn(async (cx) => {
      const current = () => this.page === p && this.shown();
      try {
        const next = await work(current, cx);
        if (current() && next) {
          this.show(next, cx);
        }
      } catch (error) {
        if (current()) {
          p.error = String(error);
        }
      } finally {
        p.busy = false;
        cx.notify();
      }
    });
  }

  edit(cx: Context, rule?: Rule, trigger?: Branch) {
    const space = host.spaces().find((s) => s.active);
    const cwd = space && !space.machine ? localCheckout()?.cwd || space.folder : "";
    const p = page(
      "form",
      rule ? "Edit rule" : trigger ? "New PR automation" : "New scheduled task",
      this.page,
    ) as Form;
    p.rule = rule;
    p.trigger = rule?.trigger ?? trigger;
    p.mode = p.trigger?.kind ?? "days";
    p.days = [...(p.trigger?.days ?? [1, 2, 3, 4, 5])];
    p.agent = rule?.agent ?? "codex";
    const source = {
      cwd: cwd || host.home(),
      ...rule,
      start: p.trigger?.start ?? date(Date.now()),
      every: String(p.trigger?.every ?? 1),
      time: p.trigger?.time ?? "09:00",
    };
    for (const [key, input] of Object.entries(this.inputs)) {
      input.set_value(source[key as Field] ?? "");
    }
    this.show(p, cx);
  }

  newPR(cx: Context) {
    const checkout = localCheckout();
    if (!checkout) {
      this.page.error = "Select a local terminal in a GitHub checkout.";
      cx.notify();
      return;
    }
    const { space, cwd, key } = checkout;
    this.request(cx, async (current, cx) => {
      const checkSession = () => {
        if (!current() || localCheckout()?.key !== key) {
          throw new Error("Session changed. Select the checkout again.");
        }
      };
      const exec = (...args: Parameters<typeof host.exec>) => {
        checkSession();
        return host.exec(...args);
      };
      const { repo, branch } = await discoverCheckout(exec, cwd);
      if (!branch) {
        throw new Error("Check out a branch before creating this rule.");
      }
      checkSession();
      this.edit(cx, undefined, { kind: "pr", repo, branch, space });
      this.inputs.cwd.set_value(cwd);
    });
  }

  save(cx: Context, p: Form) {
    const value = (k: Field) => this.inputs[k].value().trim();
    const trigger = (
      p.mode === "pr"
        ? p.trigger
        : {
            kind: p.mode,
            start: value("start"),
            time: value("time"),
            ...(p.mode === "weekly" ? { days: p.days } : p.mode === "days" ? { every: Number(value("every")) } : {}),
          }
    ) as Trigger;
    const fields = {
      name: value("name"),
      prompt: value("prompt"),
      cwd: this.inputs.cwd.value(),
      agent: p.agent,
      model: value("model"),
      effort: value("effort"),
      stop: value("stop"),
      command: p.agent === "custom" ? value("command") : "",
      trigger,
    };
    this.request(cx, async () => {
      if (trigger.kind === "pr" && !p.rule && !host.spaces().some((s) => s.id === trigger.space && !s.machine)) {
        throw new Error("The original session closed. Start a new rule in the right session.");
      }
      const saved = (await this.store.save(p.rule, fields, Date.now()))!;
      this.rules = [...this.rules.filter((r) => r.id !== saved.id), saved];
      return { ...page("detail", saved.name, this.home()), id: saved.id };
    });
  }

  form(p: Form): Array<Row> {
    const choice = <K extends "agent" | "mode">(key: K, title: string, values: Record<string, string>) => ({
      id: key,
      title,
      note: values[p[key]],
      tag: "‹   ›",
      cycle: (step: number) => {
        const keys = Object.keys(values) as Array<Form[K]>;
        p[key] = keys[Math.max(0, Math.min(keys.length - 1, keys.indexOf(p[key]) + step))];
      },
      action: (cx: Context) =>
        this.show({ ...page("options", title, p), key, values, at: Object.keys(values).indexOf(p[key]) }, cx),
    });
    const event = p.mode === "pr";
    return [
      field("name"),
      field("prompt"),
      ...(event
        ? [
            row(
              "watch",
              "PR opened · " + (host.spaces().find((s) => s.id === p.trigger!.space)?.name || "Session closed"),
              null,
              describe(p.trigger!),
            ),
          ]
        : [
            choice("mode", "Schedule", schedules),
            ...(p.mode === "days"
              ? [field("every")]
              : p.mode === "weekly"
                ? [
                    row(
                      "days",
                      "Weekdays",
                      (cx) => this.show(page("days", "Choose weekdays", p), cx),
                      p.days.map((i) => weekdays[i]).join(", ") || "None",
                    ),
                  ]
                : []),
            field("start"),
            field("time"),
          ]),
      choice("agent", "Agent", agents),
      ...(p.agent === "custom" ? [field("command")] : []),
      field("model"),
      field("effort"),
      field("stop"),
      ...(event
        ? [row("path", "Working folder", null, this.inputs.cwd.value())]
        : [
            field("cwd"),
            row("folder", "Choose folder…", (cx) =>
              this.request(cx, async (current) => {
                const folder = await host.pickFolder();
                if (folder && current()) {
                  this.inputs.cwd.set_value(folder);
                }
              }),
            ),
          ]),
      row(
        "save",
        p.rule ? "Save changes" : "Save and enable",
        (cx) => this.save(cx, p),
        event ? "Poll GitHub every minute via gh" : "Local time · catch up once",
      ),
    ];
  }

  output(cx: Context, run: Pick<Run, "id"> & { address?: string }) {
    const { address } = run;
    this.request(cx, async (current) => {
      if (!address || !/^t[0-9a-z]+$/.test(address) || !/^[a-z0-9-]+$/.test(run.id)) {
        throw new Error("Invalid run.");
      }
      const info = await host.hc(["get", "--json", address]);
      if (!runInfo(info, run.id)) {
        throw new Error("This run is no longer available in Core.");
      }
      if (!current()) {
        return;
      }
      const result = await host.hc(["read", "--json", "--lines", "320", address]);
      if (result.code !== 0) {
        throw new Error("Core could not read this run.");
      }
      const data = commandData(result);
      if (!isObject(data) || typeof data.text !== "string") {
        throw new Error("Invalid output from Core.");
      }
      const { text } = data;
      return { ...page("result", "Run output", this.page), text: text.slice(-16_000) || "No output." };
    });
  }

  rows(p: Page): Array<Row> {
    switch (p.kind) {
      case "archive":
        return this.archiveRows(p);
      case "brief":
        return briefRows(p.report);
      case "list":
        return [
          ...(!this.tasks
            ? [row("new-pr", "New PR automation", (cx) => this.newPR(cx), "Watch the current session’s branch")]
            : []),
          row("new", "New scheduled task", (cx) => this.edit(cx), "Once, every N days or selected weekdays"),
          ...this.rules
            .filter((r) => !this.tasks || r.trigger.kind !== "pr")
            .map((r) =>
              row(
                r.id,
                r.name,
                (cx) => this.show({ ...page("detail", r.name, p), id: r.id }, cx),
                describe(r.trigger),
                status(r),
              ),
            ),
        ];
      case "form":
        return this.form(p);
      case "days":
        return [
          ...weekdays.map((name, i) =>
            row(
              name,
              name,
              () => {
                p.parent.days = p.parent.days.includes(i)
                  ? p.parent.days.filter((d) => d !== i)
                  : [...p.parent.days, i].sort();
              },
              null,
              p.parent.days.includes(i) ? "✓" : "",
            ),
          ),
          row("done", "Done", (cx) => this.back(cx)),
        ];
      case "options":
        return Object.entries(p.values).map(([key, title]) =>
          row(
            key,
            title,
            (cx) => {
              (p.parent as Record<"agent" | "mode", string>)[p.key] = key;
              this.back(cx);
            },
            null,
            p.parent[p.key] === key ? "✓" : "",
          ),
        );
      case "delete":
        return [
          row("cancel", "Keep rule", (cx) => this.back(cx)),
          row(
            "remove",
            "Delete rule and run history",
            (cx) =>
              this.request(cx, async () => {
                await this.store.remove(p.rule);
                this.rules = this.rules.filter((r) => r.id !== p.rule.id);
                return this.home();
              }),
            p.rule.name,
          ),
          ...(p.rule.trigger.kind === "pr"
            ? []
            : [{ id: "kept", text: "Saved Briefs stay in the Artifacts archive." }]),
        ];
      case "result":
        return p.text
          .split("\n")
          .slice(-320)
          .map((title, i) => ({ id: String(i), text: title || " " }));
      case "detail": {
        const r = this.rules.find((r) => r.id === p.id);
        if (!r) {
          return [row("missing", "Rule removed", (cx) => this.back(cx))];
        }
        const event = r.trigger.kind === "pr";
        const active = r.active;
        const live = active && host.terminals().find((t) => t.state === "live" && localRun(t, active.id));
        const next = event ? null : schedule(r.trigger as Calendar, r.since, r.last, Date.now()).next;
        const upcoming = event
          ? "PR opened · " + describe(r.trigger)
          : r.enabled && next !== null
            ? "Next · " + stamp(next)
            : describe(r.trigger);
        return [
          row("edit", "Edit rule", (cx) => this.edit(cx, r), upcoming, status(r)),
          ...(!event && !r.active
            ? [
                row(
                  "run",
                  "Run now",
                  () => {
                    host.run("automation-runner.now:" + r.id + ":" + r.revision);
                  },
                  "Leaves the schedule unchanged",
                ),
              ]
            : []),
          row(r.enabled ? "pause" : "resume", r.enabled ? "Pause" : "Resume", (cx) =>
            this.request(cx, async () => {
              const updated = (await this.store.toggle(r, Date.now()))!;
              this.rules = this.rules.map((item) => (item.id === r.id ? updated : item));
              return { ...page("detail", r.name, p.parent), id: r.id };
            }),
          ),
          ...(!event
            ? [
                row(
                  "artifacts",
                  "Artifacts",
                  (cx) =>
                    this.show(
                      {
                        ...page("archive", r.name + " · Artifacts", p),
                        taskId: r.id,
                        dirty: true,
                      },
                      cx,
                    ),
                  "All Briefs for this task",
                  "View ›",
                ),
              ]
            : []),
          ...(!r.active
            ? [row("delete", "Delete…", (cx) => this.show({ ...page("delete", "Delete rule?", p), rule: r }, cx))]
            : []),
          ...(r.error ? [{ id: "error", text: r.error }] : []),
          { id: "summary", text: [agents[r.agent], r.model, r.effort].filter(Boolean).join(" · ") + "\n" + r.cwd },
          { id: "instructions", text: r.prompt + (r.stop ? "\nStop when: " + r.stop : "") },
          { id: "history", text: "Recent runs" },
          ...(active
            ? [
                row(
                  "live-" + active.id,
                  "Running",
                  live ? (cx) => this.output(cx, { ...active, address: live.address }) : null,
                  stamp(active.started),
                  live ? "Output ›" : "",
                ),
              ]
            : []),
          ...r.history.map((run) =>
            row(
              run.id,
              run.status,
              run.address ? (cx) => this.output(cx, run) : null,
              stamp(run.started) + " · " + run.reason,
              run.address ? "Output ›" : "",
            ),
          ),
          ...(!r.active && !r.history.length ? [{ id: "empty", text: "No recent runs." }] : []),
        ];
      }
    }
  }

  pick(p: Page, cx: Context, clicked?: string, key?: string) {
    if (p !== this.page || p.busy || !this.shown() || !p.selection.listIds) {
      return;
    }
    const rows = this.rows(p);
    const item = clicked === undefined ? p.selection.chosen(rows, p.at) : rows.find((r) => r.id === clicked);
    if (!item) {
      return;
    }
    p.at = p.selection.listIds.indexOf(item.id);
    if (this.typing && !item.input) {
      this.normal(cx);
    }
    this.nav.select();
    if (item.input) {
      this.inputs[item.id].focus();
    } else if (key === "left" || key === "right") {
      item.cycle?.(key === "left" ? -1 : 1);
    } else if (key !== "type") {
      item.action?.(cx);
    }
    cx.notify();
  }

  move(key: string, cx: Context) {
    const p = this.page;
    if (this.typing || p.busy || !this.shown()) {
      return;
    }
    if (key === "cancel" || (key === "left" && (p.kind === "archive" || p.kind === "brief"))) {
      return this.back(cx);
    }
    if (key === "right" && p.kind === "archive") {
      return this.pick(p, cx);
    }
    if (["pick", "type", "left", "right"].includes(key)) {
      if ((key === "left" || key === "right") && !p.selection.chosen(this.rows(p), p.at)?.cycle) {
        return;
      }
      return this.pick(p, cx, undefined, key);
    }
    const count = p.selection.listIds?.length;
    if (!count) {
      return;
    }
    const delta = key === "page-up" ? -6 : key === "page-down" ? 6 : 0;
    p.at = listIndex(p.at + delta, key, count);
    this.reveal = true;
    cx.notify();
  }

  line(item: Row, p: Page, index: number, t: Theme) {
    const selected = !this.typing && this.nav.inside && p.at === index;
    const line = v_flex()
      .id("auto-" + item.id)
      .flex_none()
      .rounded(6)
      .px(9)
      .py(7)
      .gap(4)
      .when(selected, (el) => el.bg(t.selected));
    if (item.draw) {
      line.whitespace_normal().child(item.draw(t));
      if (item.action) {
        line
          .cursor_pointer()
          .hover((s) => s.bg(t.hover))
          .on_click((_e, cx) => this.pick(p, cx, item.id));
      }
    } else if (item.input) {
      const input = this.inputs[item.id];
      const multi = item.id === "prompt" || item.id === "command";
      line.child(div().text_size(11).text_color(t.muted).child(item.title!)).child(
        (multi ? Textarea.new(input as TextareaState) : Input.new(input as InputState))
          .h(multi ? 78 : 32)
          .p(6)
          .rounded(5)
          .border_1()
          .border_color(this.typing === item.id ? t.accent : t.border)
          .bg(t.input)
          .text_size(13)
          .text_color(t.foreground),
      );
    } else if (item.text !== undefined) {
      line
        .whitespace_normal()
        .text_color(item.id === "history" ? t.accent : t.muted)
        .child(item.text);
    } else {
      const primary = ["new", "new-pr", "save"].includes(item.id);
      if (item.action) {
        line
          .cursor_pointer()
          .hover((s) => s.bg(t.hover))
          .on_click((_e, cx) => this.pick(p, cx, item.id));
      }
      line
        .tooltip(item.note || item.title!)
        .child(
          h_flex()
            .items_center()
            .gap(5)
            .child(
              div()
                .min_w(0)
                .flex_1()
                .truncate()
                .font_medium()
                .text_color(primary ? t.accent : item.id === "remove" ? t.ansi1 : t.foreground)
                .child((item.id.startsWith("new") ? "＋  " : "") + item.title),
            )
            .when(!!item.tag, (el) => el.child(div().flex_none().text_size(11).text_color(t.accent).child(item.tag!))),
        )
        .when(!!item.note, (el) => el.child(div().truncate().text_size(11.5).text_color(t.muted).child(item.note!)));
    }
    return this.nav.mark(line, selected);
  }

  render() {
    const t = host.theme(),
      p = this.page;
    const rows = this.rows(p);
    const title = p.kind === "detail" ? (this.rules.find((r) => r.id === p.id)?.name ?? p.title) : p.title;
    const before = p.at;
    p.at = p.selection.reconcile(rows, p.at, (r) => r.id);
    if (p.at >= 0 && (this.reveal || before !== p.at)) {
      this.scroll.scroll_to_item(p.at);
    }
    this.reveal = false;
    const button = (id: string, label: string, action: Action) =>
      div()
        .id(id)
        .px(7)
        .py(4)
        .rounded(5)
        .cursor_pointer()
        .hover((s) => s.bg(t.hover))
        .on_click((_e, cx) => {
          if (this.page === p && this.shown()) {
            action(cx);
          }
        })
        .child(label);
    const root = v_flex()
      .id(this.id)
      .size_full()
      .overflow_hidden()
      .text_size(13)
      .text_color(t.foreground)
      .when(this.nav.enabled, (el) => this.nav.bindEditor(el, (_e, cx) => this.normal(cx)))
      .on_key_down((e, cx) => {
        if (this.typing && dialogShortcut(e, "cancel", "escape")) {
          this.normal(cx);
          cx.stop_propagation();
        }
      })
      .child(
        h_flex()
          .h(36)
          .px(7)
          .gap(7)
          .flex_none()
          .items_center()
          .border_b(1)
          .border_color(t.border)
          .when(!!p.parent, (el) => el.child(button("back", "←", (cx) => this.back(cx))))
          .child(
            svg(
              "mods/workspace-chrome/" +
                (p.kind === "archive" || p.kind === "brief" ? "artifacts" : this.tasks ? "clock" : "automation") +
                ".svg",
            )
              .size(14)
              .text_color(t.muted),
          )
          .child(div().flex_1().min_w(0).truncate().font_semibold().child(title))
          .child(button("close", "×", () => this.nav.close())),
      );
    if (p.kind === "archive" && !p.error && (p.dirty || p.loading || p.data)) {
      const d = p.data;
      const count = d?.total
        ? "  ·  " + (d.offset + 1) + "–" + (d.offset + d.items.length + d.skipped) + " of " + d.total
        : "";
      root.child(
        div()
          .px(14)
          .py(7)
          .text_size(11.5)
          .flex_none()
          .text_color(t.muted)
          .child(p.loading || !d ? "Reading Briefs…" : (p.taskId ? "This task" : "All scheduled tasks") + count),
      );
    }
    const error = (p.kind === "archive" || p.kind === "brief" ? null : this.readError) || p.error;
    if (error || p.busy) {
      root.child(
        div()
          .px(12)
          .py(6)
          .text_color(error ? t.ansi1 : t.muted)
          .whitespace_normal()
          .child(error || "Working…"),
      );
    }
    if (p.kind === "list" && !error) {
      root.child(
        div()
          .px(14)
          .py(7)
          .text_size(11.5)
          .flex_none()
          .text_color(t.dim)
          .child(this.tasks ? "Schedules · local time" : "All rules · scheduled and event-driven"),
      );
    }
    root.child(
      div()
        .flex_1()
        .min_h(0)
        .relative()
        .child(
          v_flex()
            .id("rules-list")
            .absolute()
            .inset_0()
            .overflow_y_scroll()
            .track_scroll(this.scroll)
            .p(7)
            .gap(3)
            .children(rows.map((item, index) => this.line(item, p, index, t))),
        )
        .child(Scrollbar.vertical("rules-list").absolute().inset_0()),
    );
    if (p.kind === "form" || p.kind === "list") {
      root.child(
        div()
          .px(14)
          .py(9)
          .border_t(1)
          .border_color(t.border)
          .flex_none()
          .text_size(11.5)
          .text_color(t.muted)
          .whitespace_normal()
          .child(
            p.kind === "form"
              ? "Runs with your permissions. Each run starts fresh."
              : "Runs while Desktop is open in the main layout. Closing this panel keeps rules enabled.",
          ),
      );
    }
    return this.nav.frame(root);
  }
}
