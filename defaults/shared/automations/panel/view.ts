import type { Page, Row, Form, Action, Work } from "./pages.js";
import { row, page } from "./pages.js";
import { archiveRows, leaveArchive, reload } from "./artifacts.js";
import { RuleList } from "./rule-list.js";
import { visibleMod } from "../../desktop/visibility.js";
import type { Context, AsyncContext } from "gpui-kit";
import type { Theme } from "../../../frontend.js";
import type { Branch, Run, Rule } from "../../../types/automations.js";

import { formRows, weekdayRows } from "./form.js";
import { fields, draft, readForm } from "../rule-form.js";
import { View, div, svg } from "gpui-kit";
import { h_flex, v_flex, Input, InputState, Textarea, TextareaState, ScrollHandle, Scrollbar } from "gpui-base";
import {
  appHome,
  checking,
  exec,
  focused,
  hc,
  home,
  layout,
  panes,
  pickFolder,
  readTextFile,
  run,
  spaces,
  terminals,
  theme,
  window,
  writeTextFile,
} from "herdr";
import { runInfo, commandData } from "../run-info.js";
import { isObject } from "../../json.js";
import { Utility } from "../../desktop/utility.js";
import { dialogShortcut } from "../../input/dialog-keys.js";
import { listIndex } from "../../input/selection.js";
import { Rules, localRun } from "../rules.js";
import { detailRows, ruleSummary } from "./details.js";
import { discoverCheckout } from "../../projects/checkout.js";
import { briefRows } from "../brief-view.js";

function editor(key: string, placeholder: string, submit: Action) {
  if (key === "prompt" || key === "command") {
    const state = TextareaState.new({ placeholder, rows: 3 });
    return { state, draw: () => Textarea.new(state).h(78) };
  }
  const state = InputState.new({ placeholder });
  state.on("submit", (_e, cx) => submit(cx));
  return { state, draw: () => Input.new(state).h(32) };
}

// A focused layout block can report the active space but another
// terminal's cwd. Bind discovery to the session's own terminal pane.
function localCheckout() {
  const space = spaces().find((s) => s.active);
  const focus = focused();
  if (!space || space.machine || !focus?.pane || focus.shown || focus.space !== space.id) {
    return;
  }
  const pane = panes().find((p) => p.pane === focus.pane && p.tab === focus.tab);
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

function sessionOpen(id: string) {
  return spaces().some((s) => !s.machine && s.id === id);
}

type UtilityId = "tasks" | "automations" | "artifacts";
export function automationPanel(id: UtilityId) {
  return class extends Panel {
    init(_props: unknown, cx: AsyncContext) {
      this.setup(id, cx);
    }
  };
}

export class Panel extends View {
  declare id: UtilityId;
  declare nav: Utility;
  declare store: Rules;
  declare scroll: ScrollHandle;
  declare list: RuleList;
  declare inputs: Record<string, ReturnType<typeof editor>>;
  declare page: Page;
  declare typing?: string | null;
  declare reveal?: boolean;

  setup(id: UtilityId, cx: AsyncContext) {
    this.id = id;
    this.nav = new Utility(id, cx, (key, cx) => this.move(key, cx));
    this.store = new Rules({ appHome, readTextFile, writeTextFile });
    this.scroll = ScrollHandle.new();
    this.list = new RuleList();
    this.inputs = {};
    this.page = this.home();
    for (const [key, [, placeholder]] of Object.entries(id === "artifacts" ? {} : fields)) {
      const input = editor(key, placeholder, (cx) => this.normal(cx));
      this.inputs[key] = input;
      input.state.on("focus", (_e, cx) => {
        const at = this.page.selection.indexOf(key);
        if (this.page.kind !== "form" || at < 0 || !this.shown()) {
          return;
        }
        this.page.at = at;
        this.typing = key;
        this.nav.input(true);
        cx.notify();
      });
      input.state.on("blur", (_e, cx) => {
        if (this.typing !== key) {
          return;
        }
        this.typing = null;
        this.nav.input(false);
        cx.notify();
      });
    }
    if (checking()) {
      return;
    }
    this.refresh(cx);
    cx.timer.every(500, (cx) => this.refresh(cx));
  }

  get tasks() {
    return this.id === "tasks";
  }

  home(): Page {
    if (this.id === "artifacts") {
      return { ...page("archive", "Artifacts"), dirty: false };
    }
    return page("list", this.tasks ? "Scheduled Tasks" : "Automations");
  }

  shown() {
    return !checking() && window()?.visible && visibleMod(layout(), this.id);
  }

  refresh(cx: Context) {
    if (!this.shown()) {
      const archive =
        this.page.kind === "archive" &&
        (this.page.parent ||
          this.page.data ||
          this.page.error ||
          this.page.loading ||
          this.page.readError ||
          this.page.dirty);
      this.close();
      if (this.typing) {
        this.typing = null;
        this.nav.input(false);
      }
      if (this.page.busy || this.page.kind === "result" || this.page.kind === "brief" || archive) {
        this.page = this.home();
      }
      return;
    }
    if (this.page.kind === "archive") {
      const p = this.page;
      if (p.dirty) {
        reload(this, p, cx, p.data?.offset ?? 0);
      }
      return;
    }
    if (this.page.kind === "list" || this.page.kind === "detail") {
      this.list.refresh(this, cx, this.store);
    }
  }

  show(p: Page, cx: Context) {
    this.close();
    this.page = p;
    if (p.kind === "archive") {
      p.dirty = true;
      this.refresh(cx);
    }
    this.reveal = true;
    cx.notify();
  }

  close() {
    this.page.loading = undefined;
    this.page.readError = undefined;
    if (this.page.kind === "archive") {
      leaveArchive(this.page);
    }
  }

  normal(cx: Context) {
    const input = this.typing ? this.inputs[this.typing].state : undefined;
    this.typing = null;
    this.nav.normal();
    this.nav.restoreFocus(input);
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
    p.loading = undefined;
    p.readError = undefined;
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
    const space = spaces().find((s) => s.active);
    const cwd = space && !space.machine ? localCheckout()?.cwd || space.folder : "";
    const { form, initial } = draft(cwd || home(), rule, trigger);
    const title = rule ? "Edit rule" : trigger ? "New PR automation" : "New scheduled task";
    const p: Form = { ...page("form", title, this.page), ...form };
    for (const [key, value] of Object.entries(initial)) {
      this.inputs[key].state.set_value(value);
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
      const checkedExec = (...args: Parameters<typeof exec>) => {
        checkSession();
        return exec(...args);
      };
      const { repo, branch } = await discoverCheckout(checkedExec, cwd);
      if (!branch) {
        throw new Error("Check out a branch before creating this rule.");
      }
      checkSession();
      this.edit(cx, undefined, { kind: "pr", repo, branch, space });
      this.inputs.cwd.state.set_value(cwd);
    });
  }

  save(cx: Context, p: Form) {
    const fields = readForm(p, (key) => this.inputs[key].state.value());
    const { trigger } = fields;
    this.request(cx, async () => {
      if (trigger.kind === "pr" && !p.rule && !sessionOpen(trigger.space)) {
        throw new Error("The original session closed. Start a new rule in the right session.");
      }
      const saved = await this.store.save(p.rule, fields, Date.now());
      this.list.update(saved.id, saved);
      return { ...page("detail", saved.name, this.home()), id: saved.id };
    });
  }

  branchSource(space: string) {
    return {
      name: spaces().find((s) => s.id === space)?.name || "Session closed",
      folder: this.inputs.cwd.state.value(),
    };
  }

  chooseFolder(cx: Context) {
    this.request(cx, async (current) => {
      const folder = await pickFolder();
      if (folder && current()) {
        this.inputs.cwd.state.set_value(folder);
      }
    });
  }

  toggle(cx: Context, rule: Rule) {
    const parent = this.page.parent;
    this.request(cx, async () => {
      const updated = await this.store.toggle(rule, Date.now());
      this.list.update(updated.id, updated);
      return { ...page("detail", updated.name, parent), id: updated.id };
    });
  }

  runNow(rule: Rule) {
    run("automation-runner.now:" + rule.id + ":" + rule.revision);
  }

  output(cx: Context, run: Pick<Run, "id"> & { address?: string }) {
    const { address } = run;
    this.request(cx, async (current) => {
      if (!address || !/^t[0-9a-z]+$/.test(address) || !/^[a-z0-9-]+$/.test(run.id)) {
        throw new Error("Invalid run.");
      }
      const info = await hc(["get", "--json", address]);
      if (!runInfo(info, run.id)) {
        throw new Error("This run is no longer available in Core.");
      }
      if (!current()) {
        return;
      }
      const result = await hc(["read", "--json", "--lines", "320", address]);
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
        return archiveRows(this, p);
      case "brief":
        return briefRows(p.report);
      case "list":
        return [
          ...(!this.tasks
            ? [row("new-pr", "New PR automation", (cx) => this.newPR(cx), "Watch the current session’s branch")]
            : []),
          row("new", "New scheduled task", (cx) => this.edit(cx), "Once, every N days or selected weekdays"),
          ...this.list.items
            .filter((r) => !this.tasks || r.trigger.kind !== "pr")
            .map((r) => {
              const { description, status } = ruleSummary(r, sessionOpen);
              return row(
                r.id,
                r.name,
                (cx) => this.show({ ...page("detail", r.name, p), id: r.id }, cx),
                description,
                status,
              );
            }),
        ];
      case "form":
        return formRows(this, p);
      case "days":
        return weekdayRows(this, p.parent);
      case "options":
        return p.choices;
      case "delete":
        return [
          row("cancel", "Keep rule", (cx) => this.back(cx)),
          row(
            "remove",
            "Delete rule and run history",
            (cx) =>
              this.request(cx, async () => {
                await this.store.remove(p.rule);
                this.list.update(p.rule.id);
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
        const r = this.list.items.find((r) => r.id === p.id);
        if (!r) {
          return [row("missing", "Rule removed", (cx) => this.back(cx))];
        }
        const active = r.active;
        const live = active && terminals().find((t) => t.state === "live" && localRun(t, active.id));
        return detailRows(this, p, r, ruleSummary(r, sessionOpen), live?.address);
      }
    }
  }

  pick(p: Page, cx: Context, clicked?: string, key?: string) {
    if (p !== this.page || p.busy || !this.shown()) {
      return;
    }
    const choice = p.selection.pick(this.rows(p), clicked ?? p.at);
    const cycle = key === "left" || key === "right";
    if (!choice || (cycle && !choice.item.cycle)) {
      return;
    }
    const { at, item } = choice;
    p.at = at;
    if (this.typing && !item.input) {
      this.normal(cx);
    }
    this.nav.select();
    if (item.input) {
      this.inputs[item.id].state.focus();
    } else if (cycle) {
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
      return this.pick(p, cx, undefined, key);
    }
    const count = p.selection.count;
    if (!count) {
      return;
    }
    const delta = key === "page-up" ? -6 : key === "page-down" ? 6 : 0;
    p.at = listIndex(p.at + delta, key, count);
    this.reveal = true;
    cx.notify();
  }

  line(item: Row, p: Page, index: number, t: Theme) {
    const { title = item.id, tag = "" } = item;
    const note = item.note ?? "";
    const selected = !this.typing && this.nav.inside && p.at === index;
    const line = v_flex()
      .id("auto-" + item.id)
      .flex_none()
      .rounded(6)
      .px(9)
      .py(7)
      .gap(4)
      .when(selected, (el) => el.bg(t.selected));
    if (item.action) {
      line
        .cursor_pointer()
        .hover((s) => s.bg(t.hover))
        .on_click((_e, cx) => this.pick(p, cx, item.id));
    }
    if (item.draw) {
      line.whitespace_normal().child(item.draw(t));
    } else if (item.input) {
      line.child(div().text_size(11).text_color(t.muted).child(title)).child(
        this.inputs[item.id]
          .draw()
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
      line
        .tooltip(note || title)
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
                .child((item.id.startsWith("new") ? "＋  " : "") + title),
            )
            .when(!!tag, (el) => el.child(div().flex_none().text_size(11).text_color(t.accent).child(tag))),
        )
        .when(!!note, (el) => el.child(div().truncate().text_size(11.5).text_color(t.muted).child(note)));
    }
    return this.nav.mark(line, selected);
  }

  render() {
    const t = theme(),
      p = this.page;
    const rows = this.rows(p);
    const title = p.kind === "detail" ? (this.list.items.find((r) => r.id === p.id)?.name ?? p.title) : p.title;
    const before = p.at;
    p.at = p.selection.reconcile(rows, p.at);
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
    const error = p.readError || p.error;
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
