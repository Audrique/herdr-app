import { View, div, image, svg } from "gpui-kit";
import type { Element, Context, AsyncContext } from "gpui-kit";
import { v_flex, h_flex, Input, Textarea, ScrollHandle, Scrollbar } from "gpui-base";
import { theme } from "herdr";
import { agents, directory } from "./shared/projects/configuration.js";
import { ProjectEditor } from "./shared/projects/dialog/editor.js";
import { dialogMode } from "./shared/input/field-outline.js";
import { dialogHints } from "./shared/input/dialog-keys.js";
import { renderBar } from "./shared/whistle/presentation/bar.js";

function logo(agent: string) {
  return (agent === "pi" ? svg("icons/pi.svg") : image(`icons/${agent}.svg`)).size(16).flex_none();
}

export default class ProjectDialog extends View {
  declare editor: ProjectEditor;
  declare scroll: ScrollHandle;
  declare revealed: string | null;
  init(_props: unknown, cx: AsyncContext) {
    this.scroll = ScrollHandle.new();
    this.editor = new ProjectEditor(cx);
  }
  render() {
    const editor = this.editor;
    const t = theme();

    const { current, review, form, error, field, typing, menu, stage: painted } = editor;
    const click = (fn: (cx: Context) => void) => (_e: unknown, cx: Context) => {
      if (!editor.busy && editor.stage === painted && editor.menu === menu) {
        fn(cx);
      }
    };

    const loading = editor.stage.step === "loading";
    const mode = dialogMode((loading || !!form) && typing);
    const color = mode.color ?? t.accent;
    const outline = (key: string) => (el: Element) => {
      if (field !== key || editor.menu) {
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
    const editable = () => editor.stage.step === "editing" && !editor.menu && !editor.options(editor.field);
    const dialog = editor.keys
      .bind(v_flex().id("project-dialog"), (key, cx) => editor.key(key, cx), editable)
      .on_action("overlay.close", (_e, cx) => editor.escape(cx))
      .size_full()
      .bg(t.popover)
      .text_size(13)
      .text_color(t.foreground);
    const root = v_flex().flex_1().min_h(0).px(18).py(12).gap(9);
    const title = review ? "Trust Worktrunk commands?" : editor.session ? editor.action : `${editor.action} space`;
    root.child(div().flex_none().text_size(16).font_semibold().child(title));
    const body = v_flex().id("fields").size_full().overflow_y_scroll().track_scroll(this.scroll).gap(9);
    const footer = h_flex().flex_none().gap(8).items_center().justify_end();
    if (review) {
      body
        .child(review.cwd)
        .child("Save approval for all commands below across branches. Code they call can change, including .envrc.")
        .children(
          review.commands.map((c) =>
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
        .child(button("back", "Back", (cx) => editor.activate("back", cx)))
        .child(button("approve", "Approve & continue", (cx) => editor.activate("approve", cx)));
    } else if (form || (loading && !editor.remove)) {
      const labels: Record<string, string> = {
        space: "Space",
        name: editor.session && editor.worktree ? "Branch" : "Name",
        folder: "Folder",
        prefix: "Session prefix",
        worktree: "Checkout",
        startup: "Open with",
        agent: "Harness",
        model: "Model",
        beforeSession: "Before session",
      };
      const defaultModel = editor.agent === "pi" ? editor.piDefault : `${agents[editor.agent]} default`;
      if (editor.original) {
        body.child(
          div()
            .text_color(t.muted)
            .truncate()
            .child(editor.original.folder || editor.original.name),
        );
      }
      if (editor.standalone) {
        body.child(div().text_color(t.muted).child("Standalone · Shell on this computer"));
      }
      if (editor.session && current) {
        body.child(
          div()
            .text_color(t.muted)
            .truncate()
            .tooltip(current.folder)
            .child(`${current.name} · ${directory(current.folder)}`),
        );
      }
      const fields = editor.fields();
      const at = fields.indexOf(field);
      if (at >= 0) {
        // Choices are direct children too: a single viewport reveals the actual
        // focused row even when the window is shorter than the full menu.
        // In session forms the only field is Name/Branch; reveal its folder too.
        const index = at + (editor.menu ? editor.menu.at + 1 : 0);
        const focus = `${field}:${index}:${typing}`;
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
        const choices = editor.options(key);
        const row = h_flex()
          .gap(10)
          .items_center()
          .flex_none()
          .child(
            div()
              .w(84)
              .text_color(key === field ? t.foreground : t.muted)
              .child(labels[key]),
          );
        if (key === "worktree") {
          for (const [value, label] of [
            [false, "Same folder"],
            [true, "New worktree"],
          ] as const) {
            const active = field === key && (editor.checkoutFocus ?? editor.worktree) === value;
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
                .bg(editor.worktree === value ? t.selected : t.background)
                .cursor_pointer()
                .hover((s) => s.bg(t.hover))
                .on_click(click((cx) => editor.select(key, value, cx)))
                .child(`${editor.worktree === value ? "●" : "○"}  ${label}`),
            );
          }
        } else if (choices) {
          const label = choices.find(([v]) => v === editor.value(key))?.[1];
          row.child(
            outline(key)(h_flex().id(key).flex_1().min_w(0).items_center().gap(8).px(10).h(34))
              .cursor_pointer()
              .hover((s) => s.bg(t.hover))
              .on_click(click((cx) => editor.activate(key, cx)))
              .when(key === "agent", (el) => el.child(logo(editor.agent)))
              .child(
                div()
                  .flex_1()
                  .truncate()
                  .child(label ?? ""),
              )
              .child(svg("mods/workspace-chrome/chevron-down.svg").size(12)),
          );
        } else if (key === "beforeSession") {
          row.child(outline(key)(Textarea.new(editor.inputs.beforeSession).flex_1().min_w(0).h(78).px(10).py(6)));
        } else if (key === "name" || key === "prefix" || key === "folder" || key === "model") {
          row.child(outline(key)(Input.new(editor.inputs[key]).flex_1().min_w(0).h(34).px(10).items_center()));
        }
        body.child(row);

        if (key === field && menu) {
          body.children(
            menu.choices.map(([value, label], i) =>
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
                .when(i === menu.at, (el) =>
                  el.bg(t.selected).child(div().absolute().inset_0().rounded(4).border(mode.width).border_color(color)),
                )
                .hover((s) => s.bg(t.hover))
                .on_click(click((cx) => editor.select(key, value, cx)))
                .when(key === "agent", (el) => el.child(logo(String(value))))
                .child(div().truncate().child(label)),
            ),
          );
          break;
        }
      }
      if (!loading && !editor.menu && !editor.remove) {
        if (editor.original) {
          body.child("Clear the name to use the automatic label. The folder and branch stay unchanged.");
        }
        if (editor.worktree && editor.session) {
          body.child(`New branch from ${current?.base ?? "the default branch"}`);
        }
        if (editor.session && current?.beforeSession) {
          body.child(
            div()
              .flex_none()
              .text_color(t.muted)
              .child(`Before session · sh -e in ${editor.worktree ? "the new worktree" : "this folder"}`),
          );
          body.child(div().flex_none().p(8).rounded(6).bg(t.raised).child(current.beforeSession));
        }
        if (current?.tabs) {
          body.child("Custom tabs · spaces.json");
        } else if (editor.startup !== "shell") {
          body.child(
            h_flex()
              .gap(8)
              .items_center()
              .text_color(t.muted)
              .child(logo(editor.agent))
              .child(
                div()
                  .truncate()
                  .child(
                    `${agents[editor.agent]} · ${editor.value("model") || defaultModel}${editor.startup === "agent+nvim" ? " + nvim" : ""}`,
                  ),
              ),
          );
        }
      }
      if (editor.remove) {
        body.child("Only the space entry will be removed. Sessions and files stay.");
      }
      if (form) {
        const saveLabel =
          editor.rename || editor.action === "Edit"
            ? "Save"
            : editor.session && current?.beforeSession
              ? "Run & start"
              : editor.action;
        footer
          .child(button("cancel", "Cancel", () => editor.closeDialog()))
          .child(button("save", saveLabel, (cx) => editor.save(cx)));
      }
    }
    const hint = typing
      ? dialogHints(["cancel", "Move"])
      : editor.menu
        ? dialogHints(["vertical", "Choose"], ["pick", "Select"], ["left", "Back"])
        : editable() && editor.keys.currentInput
          ? dialogHints(["move", "Move"], ["edit", "Edit"], ["pick", "Select"])
          : dialogHints(["move", "Move"], ["pick", "Select"]);
    const label = loading
      ? "Loading…"
      : !form
        ? dialogHints(["cancel", "Close"])
        : editor.stage.step === "setup"
          ? "Running setup…"
          : editor.busy
            ? editor.session && editor.worktree
              ? "Creating worktree…"
              : "Saving…"
            : hint;
    if (!form && error) {
      footer.child(
        button("close", "Close", () => editor.closeDialog())
          .border(mode.width)
          .border_color(color),
      );
    }
    root
      .child(div().relative().flex_1().min_h(0).child(body).child(Scrollbar.vertical("fields").absolute().inset_0()))
      .when(!!error, (el) =>
        el.child(
          div()
            .max_h(78)
            .overflow_y_scrollbar()
            .text_color(t.blocked)
            .child(error ?? ""),
        ),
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
