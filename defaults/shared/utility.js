// The panel is a Whistle target, not a Core pane. Keep the terminal supplying
// the folder selected; only the outline and navigation commands move here.
import { checking, nextCommand, props, run, shared } from "herdr";
import { managed } from "./dialog-keys.js";
import { fieldOutline } from "./field-outline.js";

export class Utility {
  constructor(field, cx, move) {
    if (checking() || props()?.selectionField !== field) return;
    this.field = field;
    cx.spawn(async (cx) => {
      for (;;) {
        const command = await nextCommand();
        if (command.startsWith("keynav-") && this.inside) move(command.slice(7), cx);
      }
    });
  }

  get enabled() {
    return !!this.field && managed();
  }

  get pane() {
    return this.enabled && shared("whistle")?.field === "panel";
  }

  get inside() {
    return this.enabled && shared("whistle")?.field === this.field;
  }

  select() {
    if (this.enabled && shared("whistle")?.mode === "whistle" && !this.inside) run(`nix-whistle.field:${this.field}`);
  }

  back() {
    if (this.enabled && shared("whistle")?.mode === "whistle") run("nix-whistle.field:panel");
  }

  frame(root) {
    return this.pane ? fieldOutline("panel", true)(root, true, 6) : root;
  }

  mark(el, selected, radius = 6) {
    return selected && this.inside ? fieldOutline(this.field, true)(el, true, radius) : el;
  }
}
