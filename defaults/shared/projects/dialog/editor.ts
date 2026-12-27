import { InputState, TextareaState } from "gpui-base";
import type { Context, AsyncContext } from "gpui-kit";
import type { SpaceInfo } from "herdr";
import { checking, home, readTextFile, shared } from "herdr";
import { textOption, dismiss } from "../../desktop/host-options.js";
import { DialogKeys } from "../../input/dialog-keys.js";
import { listIndex, listMotion, neighbor } from "../../input/selection.js";
import { preferenceMap } from "../../json.js";
import { agents, claudeModels, startups, startupTabs } from "../configuration.js";
import { STANDALONE } from "../selection.js";
import { suggestName } from "../session.js";
import type { Review } from "../worktree.js";
import { fields, readAction } from "./form.js";
import type { Form, Loading, Stage, Submission } from "./form.js";
import { selection, loadForm, targetSession } from "./load.js";
import { submit } from "./submit.js";

export class ProjectEditor {
  readonly action = readAction(textOption("action"));
  readonly target = textOption("target");
  readonly inputs: {
    name: InputState;
    folder: InputState;
    prefix: InputState;
    model: InputState;
    beforeSession: TextareaState;
  };
  readonly keys: DialogKeys;
  menu: { choices: Array<[number | string, string]>; at: number } | null = null;

  piDefault = "Pi default";
  readonly standalone: boolean;
  readonly original?: SpaceInfo;
  worktree = false;
  startup = "shell";
  agent = "pi";
  checkoutFocus?: boolean;

  stage: Stage = { step: "loading", motions: [] };

  get session() {
    return this.rename || this.action === "New session";
  }
  get rename() {
    return this.action === "Edit session";
  }
  get remove() {
    return this.action === "Remove";
  }
  get form() {
    return "form" in this.stage ? this.stage.form : undefined;
  }
  get current() {
    const form = this.form;
    return form?.projects[form.index];
  }
  get error() {
    return "error" in this.stage ? this.stage.error : undefined;
  }
  get review() {
    return "review" in this.stage ? this.stage.review : undefined;
  }
  get busy() {
    return this.stage.step === "saving" || this.stage.step === "setup" || this.stage.step === "closed";
  }

  constructor(cx: AsyncContext) {
    const line = (key: string, placeholder: string) => {
      const input = InputState.new({ placeholder });
      input.on("submit", (_e, cx) => {
        if (this.stage.step === "editing") {
          this.activate(key, cx);
        } else if (this.stage.step === "loading" && this.session && key === "name") {
          this.stage.submittedName = input.value();
        }
      });
      return input;
    };
    this.inputs = {
      name: line("name", "Name"),
      folder: line("folder", "~/projects/example"),
      prefix: line("prefix", "Defaults to space name"),
      model: line("model", "Use harness default"),
      beforeSession: TextareaState.new({
        placeholder: "Optional shell script · runs in the session folder",
        rows: 3,
      }),
    };
    this.keys = new DialogKeys(cx, this.remove ? (this.target ? "save" : "space") : "name", this.inputs, () => {
      this.menu = null;
    });

    const initial = this.target ?? textOption("initial");
    this.standalone = this.action === "New session" && (initial ?? shared("nix-whistle.project")) === STANDALONE;
    if (checking()) {
      return;
    }
    if (this.standalone) {
      this.choose({ projects: [], raw: null, index: -1 }, suggestName());
      this.inputs.name.focus();
      this.keys.autofocus(cx, 100);
      return;
    }
    cx.spawn(async (cx) => {
      try {
        const settings = preferenceMap(await readTextFile(`${home()}/.pi/agent/settings.json`));
        if (typeof settings.defaultModel === "string" && settings.defaultModel) {
          const level = settings.defaultThinkingLevel;
          this.piDefault =
            typeof level === "string" && level ? `${settings.defaultModel} · ${level}` : settings.defaultModel;
        }
      } catch {
        /* Pi still resolves its own defaults. */
      }
      cx.notify();
    });
    try {
      if (this.rename) {
        this.original = targetSession(this.target);
        this.choose({ projects: [], raw: null, index: -1 }, this.original.name);
      } else if (this.action === "Create") {
        this.choose({ projects: [], raw: null, index: -1 });
      } else if (this.stage.step === "loading") {
        this.load(initial, this.stage, cx);
      }
      if (!this.remove) {
        this.inputs.name.focus();
        this.keys.autofocus(cx, 100);
      }
    } catch (error) {
      this.stage = { step: "failed", error: String(error) };
    }
  }

  load(initial: string | undefined, loading: Loading, cx: AsyncContext) {
    const target = selection(initial, this.session);
    const project = !this.remove && target.project;
    const seed = project ? (this.session ? suggestName(project) : project.name) : "";
    if (seed) {
      this.inputs.name.set_value(seed);
    }
    cx.spawn(async (cx) => {
      try {
        const { form, suggestion } = await loadForm(target, this.session);
        if (this.stage !== loading) {
          return;
        }
        this.choose(form, suggestion, seed);
        // Fast Enter is safe only for the same plain shell and the same
        // name. Wait for fresh confirmation of any setup, tabs or checkout.
        const current = form.projects[form.index];
        if (
          loading.submittedName !== undefined &&
          this.typing &&
          this.inputs.name.value() === loading.submittedName &&
          project &&
          current?.folder === project.folder &&
          !current.beforeSession &&
          !current.worktree &&
          !startupTabs(current)
        ) {
          return this.save(cx);
        }
        // The input can run ahead of the live file read. Resolve motions
        // against the actual fields, never against stale sidebar data.
        for (const key of loading.motions) {
          if (this.typing) {
            break;
          }
          if (key === "i") {
            if (!this.menu && !this.options(this.field) && this.keys.currentInput) {
              this.keys.typing = true;
              this.keys.currentInput.focus();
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
        if (this.stage.step === "closed") {
          return;
        }
        this.stage = { step: "failed", error: String(error) };
        this.move("close", cx);
      }
      cx.notify();
    });
  }

  choose(form: Form, suggestion = "", seed?: string) {
    this.stage = { step: "editing", form };
    const project = form.projects[form.index];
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
  }

  get field() {
    return this.keys.field;
  }
  get typing() {
    return this.keys.typing;
  }

  fields() {
    return fields(this.action, this.form, this.target, this.startup);
  }

  options(key: string): Array<[string | number, string]> | undefined {
    if (key === "space") {
      return this.form?.projects.map((p, i) => [i, `${p.name} · ${p.folder}`]);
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
      return this.form?.index ?? -1;
    }
    if (key === "model") {
      return this.inputs.model.value().trim();
    }
    return key === "startup" ? this.startup : this.agent;
  }

  move(key: string, cx: Context) {
    this.menu = null;
    this.checkoutFocus = undefined;
    this.keys.move(key, cx);
  }

  select(key: string, value: number | string | boolean, cx: Context) {
    if (this.stage.step !== "editing") {
      return;
    }
    if (key === "space" && typeof value === "number") {
      this.choose({ ...this.stage.form, index: value });
    } else if (key === "model" && typeof value === "string") {
      this.inputs.model.set_value(value);
    } else if (key === "agent" && typeof value === "string") {
      if (value !== this.agent) {
        this.inputs.model.set_value("");
      }
      this.agent = value;
    } else if (key === "startup" && typeof value === "string") {
      this.startup = value;
    } else if (key === "worktree" && typeof value === "boolean") {
      this.worktree = value;
    }
    this.move(key, cx);
  }

  closeDialog() {
    this.stage = { step: "closed" };
    dismiss();
  }

  activate(key: string, cx: Context) {
    const stage = this.stage;
    if (stage.step === "review") {
      if (key === "approve") {
        this.commit(stage.form, stage.submission, cx, stage.review);
      } else if (key === "back") {
        this.stage = { step: "editing", form: stage.form };
        this.move("save", cx);
      }
      return;
    }
    if (stage.step !== "editing") {
      return;
    }
    if (key === "cancel") {
      return this.closeDialog();
    }
    if (key === "save") {
      return this.save(cx);
    }
    if (key === "worktree") {
      return this.select(key, this.checkoutFocus ?? !this.worktree, cx);
    }
    const choices = this.options(key);
    if (!choices) {
      if (this.session) {
        return this.save(cx);
      }
      const next =
        {
          name: "folder",
          folder: "prefix",
          prefix: "worktree",
          model: "beforeSession",
          beforeSession: "save",
        }[key] ?? "save";
      if (this.typing && this.keys.inputs[next]) {
        return this.keys.inputs[next].focus();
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

    if (!this.form) {
      return this.closeDialog();
    }
    if (this.menu || this.typing) {
      this.move(this.field, cx);
    } else if (this.review) {
      this.activate("back", cx);
    } else {
      this.closeDialog();
    }
  }

  key(key: string | undefined, cx: Context) {
    if (this.stage.step === "failed" && key === "enter") {
      return this.closeDialog();
    }
    if (this.busy || this.typing || !key) {
      return;
    }

    if (this.stage.step === "loading") {
      if (
        (this.action === "Edit" || this.remove) &&
        this.stage.motions.length < 64 &&
        (listMotion(key) || ["left", "right", "next", "previous", "enter", "i"].includes(key))
      ) {
        this.stage.motions.push(key);
        cx.stop_propagation();
      }
      return;
    }

    if (this.stage.step !== "editing" && this.stage.step !== "review") {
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

  save(cx: Context) {
    if (this.stage.step !== "editing" || checking()) {
      return;
    }
    const { form } = this.stage;
    const target = this.target;
    const name = this.inputs.name.value().trim();
    if (this.action === "Edit session" && this.original) {
      return this.commit(form, { action: this.action, original: this.original, name }, cx);
    }
    if (this.action === "New session") {
      return this.commit(
        form,
        { action: this.action, project: this.current, raw: form.raw, name, standalone: this.standalone },
        cx,
      );
    }
    if (this.action === "Remove") {
      return this.commit(form, { action: this.action, target, form }, cx);
    }
    const project = { ...this.current, name, folder: this.inputs.folder.value().trim() };
    project.sessionPrefix = this.inputs.prefix.value().trim() || undefined;
    project.worktree = this.worktree || undefined;
    const script = this.inputs.beforeSession.value();
    project.beforeSession = script.trim() ? script : undefined;
    if (!project.tabs) {
      project.startup = this.startup === "shell" ? undefined : this.startup;
      project.agent = project.startup ? this.agent : undefined;
      project.model = project.startup ? this.value("model") || undefined : undefined;
    }

    if (this.action === "Create") {
      this.commit(form, { action: this.action, project, target }, cx);
    } else if (this.action === "Edit") {
      this.commit(form, { action: this.action, project, target, form }, cx);
    }
  }

  commit(form: Form, submission: Submission, cx: Context, review?: Review) {
    this.stage = { step: "saving", form, review };
    this.move(this.field, cx);
    cx.spawn(async (cx) => {
      try {
        const pending = await submit(submission, review, () => {
          this.stage = { step: "setup", form };
          this.move("save", cx);
        });
        if (pending) {
          this.stage = { step: "review", form, submission, review: pending };
          this.move("back", cx);
        } else {
          this.closeDialog();
        }
      } catch (error) {
        this.stage = { step: "editing", form, error: String(error) };
        this.move("save", cx);
      }
    });
  }
}
