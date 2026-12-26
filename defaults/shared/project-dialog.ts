import type { Element, Context, AsyncContext } from "gpui-kit";
import type { SpaceInfo } from "herdr";
import type { Project } from "./projects.js";
import { View, div, image, svg } from "gpui-kit";
import { v_flex, h_flex, InputState, Input, TextareaState, Textarea, ScrollHandle, Scrollbar } from "gpui-base";
import { checking, closeOverlay, exec, home, props, readTextFile, run, setShared, shared, spaces, theme } from "herdr";
import {
  agents,
  claudeModels,
  directory,
  readProjects,
  saveProjects,
  STANDALONE,
  startups,
  startupTabs,
  validate,
} from "./projects.js";
import { ApprovalRequired, createWorktree, localBranches, prepareWorktree } from "./worktree.js";
import { dialogMode } from "./field-outline.js";
import { DialogKeys, dialogHints } from "./dialog-keys.js";
import { listIndex, neighbor } from "./selection.js";
import { renderBar } from "./bar.js";

function suggestName(project?: Project, branches: Array<string> = []) {
  const root = directory(project?.folder);
  const ids = shared("nix-whistle.space-groups")?.find((g) => g.path === root)?.sessions ?? [];
  const taken = new Set(
    spaces()
      .filter((s) => ids.includes(s.id))
      .map((s) => s.name),
  );
  let prefix = (project?.sessionPrefix ?? project?.name ?? "Session").trim();
  if (project?.worktree) {
    // biome-ignore lint/suspicious/noControlCharactersInRegex: Git ref names exclude ASCII controls.
    prefix = prefix.replaceAll(/[\s\u0000-\u001f\u007f~^:?*[\\./]+/g, "-").replaceAll(/^-+|-+$/g, "") || "session";
    for (const branch of branches) {
      taken.add(branch.split("/")[0]);
    }
  }
  let n = 1;
  while (taken.has(`${prefix}-${n}`)) {
    n++;
  }
  return `${prefix}-${n}`;
}

function expandForSession(target: string) {
  const folds = shared("nix-whistle.folded-projects");
  if (folds?.includes(target)) {
    setShared(
      "nix-whistle.folded-projects",
      folds.filter((key) => key !== target),
    );
  }
}

async function launchSession(
  project: Project | undefined,
  name: string,
  review: ApprovalRequired | null | undefined,
  raw: string | null,
  onSetup: () => void,
) {
  const root = directory(project?.folder);
  const tabs = project && startupTabs(project);
  const script = project?.beforeSession;
  const checkPlan = async () => {
    if ((await readProjects()).raw !== raw) {
      throw new Error("spaces.json changed; reopen New session");
    }
  };
  if (project) {
    await checkPlan();
  }
  const folder = project?.worktree ? await createWorktree(root!, name, project.base, review) : root;
  if (script) {
    onSetup();
    try {
      // Worktrunk may take minutes. Never run a stale plan, and never splice
      // a branch, session name or checkout path into shell source.
      if (project.worktree) {
        await checkPlan();
      }
      const { code, stderr, stdout } = await exec("/bin/sh", ["-ec", "--", script], { cwd: folder!, timeout: 600_000 });
      if (code !== 0) {
        const detail = (stderr.trim() || stdout.trim()).slice(-500);
        throw new Error(`exit ${code}${detail ? `: ${detail}` : ""}`);
      }
    } catch (error) {
      const kept = project.worktree ? " Worktree kept; inspect it before retrying." : "";
      throw new Error(`Setup failed in ${folder}: ${(error as Error).message ?? error}.${kept}`, { cause: error });
    }
  }
  if (root) {
    expandForSession(root);
  }
  // run() only queues the launch. Keep the requested header for Edit and retry
  // until the sidebar sees the new session, including launches from hover.
  setShared("nix-whistle.project", root);
  run("space.new", folder ? { name, folder, project: root, machine: "", ...(tabs && { tabs }) } : { name });
}

function logo(agent: string) {
  return (agent === "pi" ? svg("icons/pi.svg") : image(`icons/${agent}.svg`)).size(16).flex_none();
}

export default class ProjectDialog extends View {
  declare action: string;
  declare remove: boolean;
  declare target?: string;
  declare rename: boolean;
  declare session: boolean;
  declare scroll: ScrollHandle;
  declare inputs: Record<string, InputState | TextareaState>;
  declare projects: Array<Project>;
  declare keys: DialogKeys;
  declare menu: { choices: Array<[number | string, string]>; at: number } | null;
  declare piDefault: string;
  declare standalone: boolean;
  declare original: SpaceInfo;
  declare error: string | null;
  declare raw: string | null;
  declare index: number;
  declare worktree: boolean;
  declare startup: string;
  declare agent: string;
  declare checkoutFocus: boolean | undefined;
  declare review: ApprovalRequired | null;
  declare busy: boolean;
  declare settingUp: boolean;
  declare revealed: string | null;
  readonly pendingMotion: Array<string> = [];
  declare submittedName?: string;

  init(_props: unknown, cx: AsyncContext) {
    this.action = props()?.action ?? "Create";
    this.remove = this.action === "Remove";
    this.target = props()?.target;
    this.rename = this.action === "Edit session";
    this.session = this.rename || this.action === "New session";
    this.scroll = ScrollHandle.new();
    this.inputs = {};
    for (const [key, placeholder] of Object.entries({
      name: "Name",
      folder: "~/projects/example",
      prefix: "Defaults to space name",
      model: "Use harness default",
    })) {
      const input = InputState.new({ placeholder });
      this.inputs[key] = input;
      input.on("submit", (_e, cx) => {
        if (this.projects) {
          this.activate(key, cx);
        } else if (this.session && key === "name") {
          this.submittedName = input.value();
        }
      });
    }
    this.inputs.beforeSession = TextareaState.new({
      placeholder: "Optional shell script · runs in the session folder",
      rows: 3,
    });
    this.keys = new DialogKeys(cx, this.remove ? (this.target ? "save" : "space") : "name", this.inputs, () => {
      this.menu = null;
    });
    this.piDefault = "Pi default";
    if (checking()) {
      return;
    }
    // Capture the explicit target before any async reads. A standalone shell
    // needs neither spaces.json nor a saved plan, even if a Space is active.
    this.standalone =
      this.action === "New session" &&
      (this.target ?? props()?.initial ?? shared("nix-whistle.project")) === STANDALONE;
    if (this.standalone) {
      this.projects = [];
      this.choose(-1, suggestName());
      this.inputs.name.focus();
      this.keys.autofocus(cx, 100);
      return;
    }
    cx.spawn(async (cx) => {
      try {
        const settings = JSON.parse((await readTextFile(`${home()}/.pi/agent/settings.json`))!);
        if (settings?.defaultModel) {
          this.piDefault = [settings.defaultModel, settings.defaultThinkingLevel].filter(Boolean).join(" · ");
        }
      } catch {
        /* Pi still resolves its own defaults. */
      }
      cx.notify();
    });
    try {
      if (this.rename) {
        this.original = this.targetSession();
        this.projects = [];
        this.choose(-1, this.original.name);
      } else if (this.action === "Create") {
        // A new space needs no saved values. Mount every editor immediately
        // and read the live file only when appending the completed draft.
        this.projects = [];
        this.choose(-1);
      } else {
        // Mount the native editor on the first frame, before disk or git can
        // answer. Only seed Name from the sidebar; never save from its cache.
        const cached = shared("nix-whistle.projects") ?? [];
        const project = !this.remove && cached[this.projectIndex(cached)];
        const seed = project ? (this.session ? suggestName(project) : project.name) : "";
        if (seed) {
          this.inputs.name.set_value(seed);
        }
        cx.spawn(async (cx) => {
          try {
            await this.loadProjects(seed);
            // Fast Enter is safe only for the same plain shell and the same
            // name. Wait for fresh confirmation of any setup, tabs or checkout.
            const current = this.projects[this.index];
            if (
              this.submittedName !== undefined &&
              this.typing &&
              this.inputs.name.value() === this.submittedName &&
              project &&
              current?.folder === project.folder &&
              !current.beforeSession &&
              !current.worktree &&
              !startupTabs(current)
            ) {
              this.save(cx);
            }
            // The input can run ahead of the live file read. Resolve motions
            // against the actual fields, never against stale sidebar data.
            for (const key of this.pendingMotion.splice(0)) {
              if (this.typing) {
                break;
              }
              if (key === "i") {
                if (!this.menu && !this.options(this.field) && this.inputs[this.field]) {
                  this.keys.typing = true;
                  this.inputs[this.field].focus();
                  this.keys.autofocus(cx, 100);
                }
                break;
              }
              // Never replay a submit, close or approval on a freshly loaded form.
              if (key === "enter" && ["save", "cancel", "approve", "back"].includes(this.field)) {
                break;
              }
              this.navigate(key, cx);
            }
          } catch (error) {
            this.error = String(error);
            this.move("close", cx);
          }
          cx.notify();
        });
      }
      if (!this.remove) {
        this.inputs.name.focus();
        this.keys.autofocus(cx, 100);
      }
    } catch (error) {
      this.error = String(error);
    }
  }

  targetSession() {
    const session = spaces().find((s) => s.id === this.target && s.tabs.length);
    if (!session) {
      throw new Error("Selected session no longer exists");
    }
    return session;
  }

  projectIndex(projects: Array<Project>, fresh = false) {
    const active = spaces().find((s) => s.active)?.id;
    const initial = this.target ?? props()?.initial;
    const selected =
      initial ??
      shared("nix-whistle.project") ??
      (active
        ? shared("nix-whistle.space-groups")?.find((g) => g.sessions.includes(active))?.path
        : directory(projects[0]?.folder));
    const index = projects.findIndex((p) => directory(p.folder) === selected);
    if ((initial || this.session) && selected && index < 0) {
      if (fresh) {
        throw new Error("Selected space no longer exists");
      }
      return -1;
    }
    return this.session ? index : Math.max(0, index);
  }

  async loadProjects(seed?: string) {
    const { projects, raw } = await readProjects();
    this.raw = raw;
    if (!this.session && !projects.length) {
      throw new Error("No spaces to manage");
    }
    const index = this.projectIndex(projects, true);
    const project = projects[index];
    const branches = this.session && project?.worktree ? await localBranches(directory(project.folder)!) : [];
    const suggestion = this.session && project ? suggestName(project, branches) : "";
    this.projects = projects;
    this.choose(index, suggestion, seed);
  }

  choose(index: number, suggestion = "", seed?: string) {
    this.index = index;
    const project = this.projects?.[index];
    this.worktree = project?.worktree ?? false;
    this.startup = project?.startup ?? "shell";
    this.agent = project?.agent ?? "pi";
    const name = this.session ? suggestion : (project?.name ?? "");
    // Refresh a stale suggestion only if it's untouched. Ctrl+A can land
    // before git answers and the replacement keystroke just after it.
    const input = this.inputs.name;
    if (seed === undefined) {
      input.set_value(name);
    } else if (name !== seed && input.value() === seed) {
      const { start, end } = input.selected_range();
      input.set_value(name);
      if (seed && start === 0 && end === seed.length) {
        input.set_selected_range({ start: 0, end: name.length });
      }
    }
    this.inputs.prefix.set_value(project?.sessionPrefix ?? "");
    this.inputs.folder.set_value(project?.folder ?? "");
    this.inputs.model.set_value(project?.model ?? "");
    this.inputs.beforeSession.set_value(project?.beforeSession ?? "");
    this.error = null;
  }

  get field() {
    return this.keys.field;
  }
  get typing() {
    return this.keys.typing;
  }

  fields() {
    if (!this.projects || this.session) {
      return ["name"];
    }
    const keys = this.index >= 0 && !this.target ? ["space"] : [];
    if (!this.remove) {
      keys.push("name", "folder", "prefix", "worktree");
      if (!this.projects?.[this.index]?.tabs) {
        keys.push("startup");
        if (this.startup !== "shell") {
          keys.push("agent", "model");
        }
      }
      keys.push("beforeSession");
    }
    return keys;
  }

  options(key: string): Array<[string | number, string]> | undefined {
    if (key === "space") {
      return this.projects.map((p, i) => [i, `${p.name} · ${p.folder}`]);
    }
    if (key === "startup") {
      return Object.entries(startups);
    }
    if (key === "agent") {
      return Object.entries(agents);
    }
    if (key === "model" && this.agent === "claude") {
      return Object.entries(claudeModels);
    }
  }

  value(key: "model"): string;
  value(key: string): string | number;
  value(key: string) {
    if (key === "space") {
      return this.index;
    }
    if (key === "model") {
      return this.inputs.model.value().trim();
    }
    return this[key as "startup" | "agent"];
  }

  move(key: string, cx: Context) {
    this.menu = null;
    this.checkoutFocus = undefined;
    this.keys.move(key, cx);
  }

  select(key: string, value: number | string | boolean, cx: Context) {
    if (key === "space") {
      this.choose(value as number);
    } else if (key === "model") {
      this.inputs.model.set_value(value as string);
    } else {
      if (key === "agent" && value !== this.agent) {
        this.inputs.model.set_value("");
      }
      (this as Record<string, unknown>)[key] = value;
    }
    this.move(key, cx);
  }

  activate(key: string, cx: Context) {
    if (key === "cancel") {
      return closeOverlay(props().overlay);
    }
    if (key === "save") {
      return this.save(cx);
    }
    if (key === "approve") {
      return this.save(cx, this.review);
    }
    if (key === "back") {
      this.review = null;
      return this.move("save", cx);
    }
    if (key === "worktree") {
      return this.select(key, this.checkoutFocus ?? !this.worktree, cx);
    }
    const choices = this.options(key);
    if (!choices) {
      if (this.session) {
        return this.save(cx);
      }
      const next = {
        name: "folder",
        folder: "prefix",
        prefix: "worktree",
        model: "beforeSession",
        beforeSession: "save",
      }[key]!;
      if (this.typing && this.inputs[next]) {
        return this.inputs[next].focus();
      }
      return this.move(next, cx);
    }
    const open = this.menu;
    this.move(key, cx);
    if (!open) {
      this.menu = {
        choices,
        at: Math.max(
          0,
          choices.findIndex(([v]) => v === this.value(key)),
        ),
      };
    }
  }

  escape(cx: Context) {
    if (this.busy) {
      return;
    }
    if (!this.projects) {
      this.submittedName = undefined;
      return closeOverlay(props().overlay);
    }
    if (this.menu || this.typing) {
      this.move(this.field, cx);
    } else if (this.review) {
      this.activate("back", cx);
    } else {
      closeOverlay(props().overlay);
    }
  }

  key(key: string | undefined, cx: Context) {
    if (!this.projects && this.error && key === "enter") {
      return closeOverlay(props().overlay);
    }
    if (this.busy || this.typing || !key) {
      return;
    }
    if (!this.projects) {
      if (
        (this.action === "Edit" || this.remove) &&
        !this.error &&
        this.pendingMotion.length < 64 &&
        [
          "left",
          "right",
          "up",
          "down",
          "first",
          "last",
          "next",
          "previous",
          "row-start",
          "row-end",
          "enter",
          "i",
        ].includes(key)
      ) {
        this.pendingMotion.push(key);
        cx.stop_propagation();
      }
      return;
    }
    this.navigate(key, cx);
    cx.stop_propagation();
    cx.notify();
  }

  navigate(key: string, cx: Context) {
    if (this.menu) {
      const { choices, at } = this.menu;
      if (key === "enter") {
        this.select(this.field, choices[at][0], cx);
      } else if (key === "left") {
        this.move(this.field, cx);
      } else {
        this.menu.at = listIndex(at, key, choices.length);
      }
    } else if (key === "enter") {
      this.activate(this.field, cx);
    }
    // Keep h/l's direct radio selection, but jumps only move the outline until Enter.
    else if (this.field === "worktree" && (key === "row-start" || key === "row-end")) {
      this.checkoutFocus = key === "row-end";
    } else if (this.field === "worktree" && (key === "left" || key === "right")) {
      this.select("worktree", key === "right", cx);
    } else {
      const rows = this.review ? [["back", "approve"]] : [...this.fields().map((field) => [field]), ["cancel", "save"]];
      const next = neighbor(rows, this.field, key);
      if (next !== this.field) {
        this.move(next, cx);
      }
    }
  }

  save(cx: Context, review?: ApprovalRequired | null) {
    if (this.busy || !this.projects || checking() || (this.review && this.review !== review)) {
      return;
    }
    const name = this.inputs.name.value().trim();
    this.error = null;
    this.busy = true;
    this.move(this.field, cx);
    cx.spawn(async (cx) => {
      try {
        if (this.rename) {
          const session = this.targetSession();
          if (session.name !== this.original.name || session.named !== this.original.named) {
            throw new Error("Session name changed; reopen to edit");
          }
          if (name !== session.name) {
            run("space.rename", { id: session.id, name });
          }
        } else if (this.session) {
          if (!name) {
            throw new Error(this.worktree ? "Enter a new branch name" : "Enter a session name");
          }
          if (this.standalone) {
            expandForSession(STANDALONE);
            // Explicit empty folder: use Core's default, not the focused cwd.
            // The native session has no folder to match, even for a saved /.
            run("space.new", { name, folder: "", machine: "" });
          } else {
            await launchSession(this.projects[this.index], name, review, this.raw, () => {
              this.review = null;
              this.settingUp = true;
              this.move("save", cx);
            });
          }
        } else {
          const { projects, raw } = this.action === "Create" ? await readProjects() : this;
          const next = [...projects];
          const project = { ...next[this.index], name, folder: this.inputs.folder.value().trim() };
          project.sessionPrefix = this.inputs.prefix.value().trim() || undefined;
          project.worktree = this.worktree || undefined;
          const script = this.inputs.beforeSession.value();
          project.beforeSession = script.trim() ? script : undefined;
          if (!project.tabs) {
            project.startup = this.startup === "shell" ? undefined : this.startup;
            project.agent = project.startup ? this.agent : undefined;
            project.model = project.startup ? this.value("model") || undefined : undefined;
          }
          if (this.remove) {
            next.splice(this.index, 1);
          } else if (this.index < 0) {
            next.push(project);
          } else {
            next[this.index] = project;
          }
          validate(next);
          if (!this.remove && project.worktree) {
            await prepareWorktree(directory(project.folder)!, review);
          }
          await saveProjects(next, raw);
          if (!this.target || this.target === shared("nix-whistle.project")) {
            setShared("nix-whistle.project", this.remove ? null : directory(project.folder));
          }
        }
        closeOverlay(props().overlay);
      } catch (error) {
        this.busy = false;
        this.settingUp = false;
        if (error instanceof ApprovalRequired) {
          this.review = error;
          this.move("back", cx);
        } else {
          this.review = null;
          this.error = String(error);
          this.move("save", cx);
        }
      }
    });
  }

  render() {
    const t = theme();
    const current = this.projects?.[this.index];
    const click = (fn: (cx: Context) => void) => (_e: unknown, cx: Context) => {
      if (!this.busy) {
        fn(cx);
      }
    };
    const loading = !this.projects && !this.error;
    const mode = dialogMode((loading || !!this.projects) && this.typing);
    const color = mode.color ?? t.accent;
    const outline = (key: string) => (el: Element) => {
      if (this.field !== key || this.menu) {
        return el.rounded(6).border(1).border_color(t.input).bg(t.background);
      }
      return el.rounded(6).border(mode.width).border_color(color).bg(t.selected);
    };
    const button = (key: string, label: string, fn: (cx: Context) => void) =>
      outline(key)(div().id(key).px(12).py(7))
        .cursor_pointer()
        .hover((s) => s.bg(t.hover))
        .on_click(click(fn))
        .child(label);
    const editable = () => !!this.projects && !this.busy && !this.menu && !this.options(this.field);
    const dialog = this.keys
      .bind(v_flex().id("project-dialog"), (key, cx) => this.key(key, cx), editable)
      .on_action("overlay.close", (_e, cx) => this.escape(cx))
      .size_full()
      .bg(t.popover)
      .text_size(13)
      .text_color(t.foreground);
    const root = v_flex().flex_1().min_h(0).px(18).py(12).gap(9);
    const title = this.review ? "Trust Worktrunk commands?" : this.session ? this.action : `${this.action} space`;
    root.child(div().flex_none().text_size(16).font_semibold().child(title));
    const body = v_flex().id("fields").size_full().overflow_y_scroll().track_scroll(this.scroll).gap(9);
    const footer = h_flex().flex_none().gap(8).items_center().justify_end();
    if (this.review) {
      body
        .child(this.review.cwd)
        .child("Save approval for all commands below across branches. Code they call can change, including .envrc.")
        .children(
          this.review.commands.map((c) =>
            v_flex()
              .gap(4)
              .bg(t.raised)
              .p(8)
              .rounded(6)
              .flex_none()
              .child(
                div()
                  .text_color(t.muted)
                  .child(`${c.phase} · ${c.name ?? "unnamed"} · ${c.approved ? "approved" : "new"}`),
              )
              .child(JSON.stringify(c.template)),
          ),
        );
      footer
        .child(button("back", "Back", (cx) => this.activate("back", cx)))
        .child(button("approve", "Approve & continue", (cx) => this.activate("approve", cx)));
    } else if (this.projects || (loading && !this.remove)) {
      const labels: Record<string, string> = {
        space: "Space",
        name: this.session && this.worktree ? "Branch" : "Name",
        folder: "Folder",
        prefix: "Session prefix",
        worktree: "Checkout",
        startup: "Open with",
        agent: "Harness",
        model: "Model",
        beforeSession: "Before session",
      };
      const defaultModel = this.agent === "pi" ? this.piDefault : `${agents[this.agent]} default`;
      if (this.rename) {
        body.child(
          div()
            .text_color(t.muted)
            .truncate()
            .child(this.original.folder || this.original.name),
        );
      }
      if (this.standalone) {
        body.child(div().text_color(t.muted).child("Standalone · Shell on this computer"));
      }
      if (this.session && current) {
        body.child(
          div()
            .text_color(t.muted)
            .truncate()
            .tooltip(directory(current.folder)!)
            .child(`${current.name} · ${directory(current.folder)}`),
        );
      }
      const fields = this.fields();
      const at = fields.indexOf(this.field);
      if (at >= 0) {
        // Choices are direct children too: a single viewport reveals the actual
        // focused row even when the window is shorter than the full menu.
        // In session forms the only field is Name/Branch; reveal its folder too.
        const index = at + (this.menu ? this.menu.at + 1 : 0);
        const focus = `${this.field}:${index}:${this.typing}`;
        if (this.revealed !== focus) {
          this.scroll.scroll_to_item(index);
        }
        this.revealed = focus;
        body.on_size_change((_size, cx) => {
          this.revealed = null;
          cx.notify();
        });
      } else {
        this.revealed = null;
      }
      for (const key of fields) {
        const choices = this.options(key);
        const row = h_flex()
          .gap(10)
          .items_center()
          .flex_none()
          .child(
            div()
              .w(84)
              .text_color(key === this.field ? t.foreground : t.muted)
              .child(labels[key]),
          );
        if (key === "worktree") {
          for (const [value, label] of [
            [false, "Same folder"],
            [true, "New worktree"],
          ] as const) {
            const active = this.field === key && (this.checkoutFocus ?? this.worktree) === value;
            row.child(
              div()
                .id(label)
                .flex_1()
                .px(10)
                .h(38)
                .items_center()
                .flex()
                .rounded(6)
                .border(active ? mode.width : 1)
                .border_color(active ? color : t.input)
                .bg(this.worktree === value ? t.selected : t.background)
                .cursor_pointer()
                .hover((s) => s.bg(t.hover))
                .on_click(click((cx) => this.select(key, value, cx)))
                .child(`${this.worktree === value ? "●" : "○"}  ${label}`),
            );
          }
        } else if (choices) {
          const label = choices.find(([v]) => v === this.value(key))?.[1];
          row.child(
            outline(key)(h_flex().id(key).flex_1().min_w(0).items_center().gap(8).px(10).h(34))
              .cursor_pointer()
              .hover((s) => s.bg(t.hover))
              .on_click(click((cx) => this.activate(key, cx)))
              .when(key === "agent", (el) => el.child(logo(this.agent)))
              .child(div().flex_1().truncate().child(label!))
              .child(svg("mods/workspace-chrome/chevron-down.svg").size(12)),
          );
        } else if (key === "beforeSession") {
          row.child(
            outline(key)(
              Textarea.new(this.inputs[key] as TextareaState)
                .flex_1()
                .min_w(0)
                .h(78)
                .px(10)
                .py(6),
            ),
          );
        } else {
          row.child(
            outline(key)(
              Input.new(this.inputs[key] as InputState)
                .flex_1()
                .min_w(0)
                .h(34)
                .px(10)
                .items_center(),
            ),
          );
        }
        body.child(row);
        if (key === this.field && this.menu) {
          body.children(
            choices!.map(([value, label], i) =>
              h_flex()
                .id(`choice-${i}`)
                .ml(94)
                .bg(t.raised)
                .flex_none()
                .items_center()
                .gap(8)
                .rounded(4)
                .px(8)
                .py(6)
                .cursor_pointer()
                .when(i === this.menu!.at, (el) =>
                  el.bg(t.selected).child(div().absolute().inset_0().rounded(4).border(mode.width).border_color(color)),
                )
                .hover((s) => s.bg(t.hover))
                .on_click(click((cx) => this.select(key, value, cx)))
                .when(key === "agent", (el) => el.child(logo(value as string)))
                .child(div().truncate().child(label)),
            ),
          );
          break;
        }
      }
      if (!loading && !this.menu && !this.remove) {
        if (this.rename) {
          body.child("Clear the name to use the automatic label. The folder and branch stay unchanged.");
        }
        if (this.worktree && this.session) {
          body.child(`New branch from ${current.base ?? "the default branch"}`);
        }
        if (this.session && current?.beforeSession) {
          body.child(
            div()
              .flex_none()
              .text_color(t.muted)
              .child(`Before session · sh -e in ${this.worktree ? "the new worktree" : "this folder"}`),
          );
          body.child(div().flex_none().p(8).rounded(6).bg(t.raised).child(current.beforeSession));
        }
        if (current?.tabs) {
          body.child("Custom tabs · spaces.json");
        } else if (this.startup !== "shell") {
          body.child(
            h_flex()
              .gap(8)
              .items_center()
              .text_color(t.muted)
              .child(logo(this.agent))
              .child(
                div()
                  .truncate()
                  .child(
                    `${agents[this.agent]} · ${this.value("model") || defaultModel}${this.startup === "agent+nvim" ? " + nvim" : ""}`,
                  ),
              ),
          );
        }
      }
      if (this.remove) {
        body.child("Only the space entry will be removed. Sessions and files stay.");
      }
      if (this.projects) {
        const saveLabel =
          this.rename || this.action === "Edit"
            ? "Save"
            : this.session && current?.beforeSession
              ? "Run & start"
              : this.action;
        footer
          .child(button("cancel", "Cancel", () => closeOverlay(props().overlay)))
          .child(button("save", saveLabel, (cx) => this.save(cx)));
      }
    }
    const hint = this.typing
      ? dialogHints(["cancel", "Move"])
      : this.menu
        ? dialogHints(["vertical", "Choose"], ["pick", "Select"], ["left", "Back"])
        : editable() && this.inputs[this.field]
          ? dialogHints(["move", "Move"], ["edit", "Edit"], ["pick", "Select"])
          : dialogHints(["move", "Move"], ["pick", "Select"]);
    const label = loading
      ? "Loading…"
      : !this.projects
        ? dialogHints(["cancel", "Close"])
        : this.settingUp
          ? "Running setup…"
          : this.busy
            ? this.session && this.worktree
              ? "Creating worktree…"
              : "Saving…"
            : hint;
    if (!this.projects && this.error) {
      footer.child(
        button("close", "Close", () => closeOverlay(props().overlay))
          .border(mode.width)
          .border_color(color),
      );
    }
    root
      .child(div().relative().flex_1().min_h(0).child(body).child(Scrollbar.vertical("fields").absolute().inset_0()))
      .when(!!this.error, (el) =>
        el.child(div().max_h(78).overflow_y_scrollbar().text_color(t.blocked).child(this.error!)),
      )
      .child(footer);
    return dialog.child(root).child(
      div()
        .h(mode.height)
        .flex_none()
        .child(renderBar({ ...mode, label }, t, () => {})),
    );
  }
}
