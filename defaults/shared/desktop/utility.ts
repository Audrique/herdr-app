import { textOption } from "./host-options.js";
// The panel is a Whistle target, not a Core pane. Keep the terminal supplying
// the folder selected; only the outline and navigation commands move here.
import type { Context, Element, ActionEvent } from "gpui-kit";
import type { InputState, TextareaState, EditorState } from "gpui-base";
import { checking, focused, nextCommand, run, shared, spaces } from "herdr";
import { managed } from "../input/dialog-keys.js";
import { fieldOutline } from "../input/field-outline.js";

export class Utility {
  declare field?: string;
  declare ownsInput: boolean;

  constructor(
    field: string,
    cx: Context,
    move: (key: string, cx: Context) => void,
    onCommand?: (command: string, cx: Context) => void,
  ) {
    if (checking() || textOption("selectionField") !== field) {
      return;
    }
    this.field = field;
    cx.spawn(async (cx) => {
      for (;;) {
        const command = await nextCommand();
        // Focus changes locally before Whistle publishes TYPE.
        if (!command.startsWith("keynav-")) {
          onCommand?.(command, cx);
        } else if (!this.ownsInput && this.inside && !this.typing) {
          move(command.slice(7), cx);
        }
      }
    });
  }

  get enabled() {
    return !!this.field && !!managed();
  }

  get pane() {
    return this.enabled && shared("whistle")?.field === "panel";
  }

  get typing() {
    return this.enabled && shared("whistle")?.utilityInput === this.field;
  }

  get inside() {
    return this.enabled && (shared("whistle")?.field === this.field || this.typing);
  }

  // Native editors own input only while focused. Keep the underlying
  // selection so dismissing a popup or leaving TYPE can return to it.
  input(active: boolean, leave: "blur" | "release" = "blur") {
    if (!this.enabled) {
      // A late blur must release the local guard even after a layout change.
      this.ownsInput = false;
      return;
    }
    if (this.ownsInput === active) {
      return;
    }
    this.ownsInput = active;
    run(`nix-whistle.utility-${active ? "input" : leave}:${this.field}`);
  }

  normal() {
    if (!this.enabled) {
      return;
    }
    // Release and select in one transition. A second, delayed field jump
    // can otherwise cancel the first stroke of a motion after Escape.
    if (this.ownsInput) {
      this.input(false, "release");
    } else if (!this.inside || shared("whistle")?.mode !== "whistle") {
      run(`nix-whistle.field:${this.field}`);
    }
  }

  // Return native focus without changing which terminal is on screen.
  // pane.focus clears a temporary terminal.show on that pane.
  restoreFocus(editor?: InputState | TextareaState | EditorState) {
    const { pane, shown } = focused() ?? {};
    if (!pane) {
      return editor?.blur();
    }
    if (shown) {
      run("terminal.show", { pane, terminal: shown });
    } else {
      run("pane.focus", { pane });
    }
  }

  bindEditor(root: Element, normal: (event: ActionEvent, cx: Context) => void) {
    if (!this.enabled) {
      return root;
    }
    return root
      .key_context("WhistleEditor")
      .on_action("nix-whistle.mode:whistle", normal)
      .on_action("nix-whistle.switch-mode", normal);
  }

  select() {
    if (this.enabled && shared("whistle")?.mode === "whistle" && !this.inside) {
      run(`nix-whistle.field:${this.field}`);
    }
  }

  back() {
    if (this.enabled && shared("whistle")?.mode === "whistle") {
      run("nix-whistle.field:panel");
    }
  }

  close() {
    if (!this.enabled) {
      return;
    }
    const space = spaces().find((s) => s.active);
    run(`sheet-tabs.close-utility:${this.field}:${encodeURIComponent(space?.id ?? "")}`);
  }

  frame(root: Element) {
    return this.enabled && shared("whistle")?.fullscreen?.id !== this.field
      ? fieldOutline("panel", true)(root, true, 6)
      : root;
  }

  mark(el: Element, selected: boolean, radius = 6) {
    return selected && this.inside ? fieldOutline(this.field, true)(el, true, radius) : el;
  }
}
