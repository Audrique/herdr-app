import type { Context } from "gpui-kit";
import type { SpaceInfo } from "herdr";
import { layout, spaces, shared, setShared, checking, run, window } from "herdr";
import type { LayoutNode } from "../../../frontend.js";
import { textOption } from "../shared/desktop/host-options.js";
import { findNode } from "../shared/desktop/sidebar.js";
import { availableUtilities } from "../shared/whistle/utilities.js";
import { SessionPanels } from "./sessions.js";
import { stackActive } from "../shared/desktop/visibility.js";

function shownPanel(panel: LayoutNode | null, body: LayoutNode | null) {
  return panel && !panel.hidden && body && !body.hidden ? (stackActive(body) ?? null) : null;
}

interface Strip {
  space?: string;
  open: string | null;
  ids: Array<string>;
  visible: boolean;
}

export class UtilityStrip {
  private readonly panels = new SessionPanels();
  private frame?: Strip;
  selected?: string;

  update(
    space: SpaceInfo | undefined,
    panel: LayoutNode | null,
    body: LayoutNode | null,
    ids: Array<string>,
    visible: boolean,
    cx: Context,
  ) {
    const frame = { space: space?.id, open: shownPanel(panel, body), ids, visible };
    if (space && panel) {
      this.panels.sync(space.id, frame.open, ids, cx);
    }
    this.frame = frame;
    this.select(this.selected && ids.includes(this.selected) ? this.selected : ids[0]);
    if (
      textOption("selectionField") === "tabs" &&
      !checking() &&
      Boolean(shared("keynav.field:utilities")) !== visible
    ) {
      setShared("keynav.field:utilities", visible ? { v: 3, label: "Utilities" } : null);
    }
    return frame;
  }

  private select(id?: string) {
    this.selected = id;
    if (textOption("selectionField") !== "tabs" || checking()) {
      return;
    }
    const selected = this.frame?.visible && id ? id : null;
    if (shared("nix-whistle.selected-utility") !== selected) {
      setShared("nix-whistle.selected-utility", selected);
    }
  }

  private context(frame: Strip, owner?: string) {
    const space = spaces().find((s) => s.active);
    if (frame.space !== space?.id || (owner !== undefined && owner !== encodeURIComponent(space?.id ?? ""))) {
      return;
    }
    const root = layout(),
      body = findNode(root, "panel-body");
    if (frame.open !== shownPanel(findNode(root, "panel"), body)) {
      return;
    }
    return { space, body };
  }

  click(frame: Strip, id: string, cx: Context) {
    if (this.frame?.visible && frame.open === this.frame.open && frame.space === this.frame.space) {
      this.activate(this.frame, id, cx);
    }
  }

  private activate(frame: Strip, id: string, cx: Context, owner?: string) {
    const context = this.context(frame, owner);
    if (!context) {
      return;
    }
    const { space, body } = context;
    // Recheck the panel stack in case it changed after the last paint.
    const controls = availableUtilities(window()?.platform, body);
    if (!frame.ids.includes(id) || !controls.some((tool) => tool.id === id)) {
      return;
    }
    this.select(id);
    cx.notify();
    const opening = frame.open !== id;
    this.panels.choose(space?.id, opening ? id : null, cx);
    // Only explicit activation takes selection from the terminal.
    const state = shared("whistle");
    if (
      state?.sticky &&
      state.mode === "whistle" &&
      textOption("selectionField") === "tabs" &&
      body?.children?.some((child) => child.id === id && child.content?.props?.selectionField === id)
    ) {
      run(opening ? "nix-whistle.field:panel" : "nix-whistle.field:main");
    }
    // Restoring a saved panel, moving across icons and merely checking a
    // layout must never start a desktop browser or take the keyboard.
    if (opening && id === "browser" && space && !space.machine && !checking()) {
      run("browser.open");
    }
  }

  navigate(command: string, cx: Context) {
    const frame = this.frame;
    if (!frame) {
      return;
    }
    if (command.startsWith("close-utility:")) {
      const [, id, owner] = command.split(":");
      // Close must work even when its icon has been disabled or hidden.
      if (!id || id !== frame.open || owner === undefined) {
        return;
      }
      const context = this.context(frame, owner);
      if (!context) {
        return;
      }
      this.panels.choose(context.space?.id, null, cx);
      if (shared("whistle")?.mode === "whistle") {
        run("nix-whistle.field:main");
      }
      return;
    }
    if (!frame.ids.length || !this.selected) {
      return;
    }
    if (command.startsWith("utility-")) {
      const [id, owner] = command.slice(8).split(":");
      return this.activate(frame, id, cx, owner);
    }
    if (shared("keynav")?.active !== "utilities") {
      return;
    }
    if (command.startsWith("keynav-pick:") || command.startsWith("keynav-close:")) {
      // Motion may arrive before the strip publishes its new selection.
      // Recheck the icon on delivery and never turn a stale close into an open.
      const [action, id, owner] = command.split(":");
      if (action === "keynav-close" && id !== frame.open) {
        return;
      }
      if (owner !== undefined && frame.visible && id === this.selected) {
        this.activate(frame, id, cx, owner);
      }
      return;
    }
    if (command === "keynav-pick") {
      return this.activate(frame, this.selected, cx);
    }
    const delta = command === "keynav-left" ? -1 : command === "keynav-right" ? 1 : 0;
    const index = frame.ids.indexOf(this.selected);
    if (delta < 0 && index === 0) {
      return run("nix-whistle.utilities-left");
    }
    const next =
      command === "keynav-current"
        ? frame.open
        : command === "keynav-enter-from-tabs" || command === "keynav-first"
          ? frame.ids[0]
          : command === "keynav-last"
            ? frame.ids.at(-1)
            : delta
              ? frame.ids[index + delta]
              : null;
    if (next && frame.ids.includes(next)) {
      this.select(next);
      cx.notify();
    }
  }
}
