// Whistle: a keyboard mode for Herdr, borrowed from vim.
//
// This is the shell (ADR 0004). Whistle's behaviour lives in the pure core, step.js; the shell
// reads Herdr into `world`, calls step on each command, key press and tick, carries out the
// effects it returns and feeds write outcomes back. It decides nothing itself.
//
// On managed main, Herdr enters Normal with "mode:whistle" and routes raw keys
// to the anchor without transferring focus. Other layouts keep the anchor's
// own focus behavior. Explicit commands and jump keys still go through step.
// Its config comes from mappings.json (this folder) and whistle.json (Herdr's home), read on
// the same poll as keys.json; the core keeps each file's last good version.
//
// Every whistle block is a 0 px keyboard anchor (ADR 0005), not the bar. Whistle
// draws no hints or settings: it publishes facts in public
// shared keys (docs/contracts/) and clients such as whistle-ui show them.

import type { Context, AsyncContext, KeyEvent, FocusHandle } from "gpui-kit";
import type { LayoutNode, WhistleState } from "../../frontend.js";
import { selectedRows, VISUAL_ACCENT, VISUAL_SECONDARY } from "./visual-lines.js";
import type { Effect, Input, Model, Commands, World, Keynav } from "../../types/whistle.js";
import { View } from "gpui-kit";
import {
  layout,
  focused,
  panes,
  run,
  shared,
  setShared,
  nextCommand,
  readTextFile,
  writeTextFile,
  appHome,
  exec,
  props,
} from "herdr";
// Through the namespace, so a Herdr without them still loads whistle, which then stands aside.
import * as herdr from "herdr";
import { start, step, STATE, SUBSCRIBERS } from "./step.js";
import { DEFAULTS, KEYS, USER } from "./config.js";
import { KEYBINDINGS, nativeStrokes } from "./bindings.js";
import { desktopKeys } from "./guide.js";
import { keyName, hcKey } from "./keynames.js";
import { renderAnchor } from "./anchor.js";
import { HOME } from "./version.js";
import { folderOf, COPIES } from "./inert.js";
import { modBlocks, entryKey, requestKey } from "./fields.js";

const FOLDER = folderOf(HOME);
const call = <T>(f: () => T) => {
  try {
    return f();
  } catch {
    return null;
  }
};

// How often the shell ticks (ms): configuration, field requests and passive state updates.
const TICK_MS = 120;
// How often the shell refreshes mappings, settings and shortcut diagnostics (ms).
const CONFIG_MS = 1000;

// A path the core names, relative to Herdr's home ("keys.json").
const home = (path: string) => `${appHome()}/${path}`;

export default class Whistle extends View {
  declare handle: FocusHandle;
  declare model: Model;
  declare configFiles: World["configFiles"];
  declare commands: Commands;
  declare failed: Array<Input>;
  declare keysText?: string | null;
  declare desktop: World["desktop"];
  declare sticky: boolean;

  init(_props: unknown, cx: AsyncContext) {
    this.handle = cx.focus_handle();
    this.model = start();
    this.configFiles = {};
    this.commands = call(() => herdr.commands()); // Herdr's commands, to check mappings against
    this.failed = []; // commands that failed when run, fed back after the effects
    if (herdr.checking?.()) {
      return;
    }
    cx.spawn(async (cx) => {
      for (;;) {
        await this.readConfig();
        await cx.sleep(CONFIG_MS);
      }
    });
    cx.spawn(async (cx) => {
      for (;;) {
        const command = await nextCommand();
        this.feed({ command });
        cx.notify();
      }
    });
    cx.timer.every(TICK_MS, (cx) => {
      const before = this.model;
      this.feed({ tick: true });
      if (this.model !== before) {
        cx.notify();
      }
    });
  }

  // Read the active keys and the host's document together. A failed
  // native reload can leave different keys installed than the file asks for.
  async readConfig() {
    const [defaults, user, rawKeys] = await Promise.all([
      readTextFile(home(`${HOME}${DEFAULTS}`)),
      readTextFile(home(USER)),
      readTextFile(home(KEYS)),
    ]);
    // Older hosts only have the JSON reader. A present but broken TOML
    // file must keep the previous bindings, even when JSON also exists.
    const source = herdr.whistleKeybindings?.();
    const bindings =
      source === undefined ? await readTextFile(home(KEYBINDINGS)) : source === null ? null : source.text;
    const keys = call(() => herdr.keys());
    const platform = call(() => herdr.window()!.platform);
    this.keysText = rawKeys;
    if (keys) {
      this.desktop = desktopKeys(keys, platform);
    }
    this.configFiles = {
      defaults,
      user,
      bindings,
      bindingsSource: source?.file,
      bindingsProblem: source?.problem,
      nativeStrokes: source && keys ? nativeStrokes(keys, platform) : undefined,
    };
  }

  // The shared state keynav needs (docs/contracts/keynav.md): the driver entry and
  // each shown mod block's entry and request slot.
  keynavShared(tree: LayoutNode) {
    const out: Keynav = { keynav: shared("keynav") ?? null };
    out[entryKey("utilities")] = shared(entryKey("utilities"));
    for (const b of modBlocks(tree)) {
      for (const k of [entryKey(b.key), requestKey(b.key)]) {
        if (!(k in out)) {
          out[k] = shared(k) ?? null;
        }
      }
    }
    return out;
  }

  // Herdr as the core sees it.
  world(input: Input): World {
    const tree = layout();
    const inputMode = herdr.whistleInputMode?.() ?? null;
    return {
      shared: this.keynavShared(tree),
      now: Date.now(),
      layout: tree,
      focused: focused(),
      panes: panes(),
      anchorFocused: this.handle.is_focused(),
      // Reuse the labels until the next poll. Only command passthrough
      // needs the complete list of effective bindings.
      desktop: this.desktop,
      keys: input.command ? call(() => herdr.keys()) : null,
      keysText: this.keysText,
      herdr: call(() => herdr.updates().app.version),
      folder: FOLDER,
      copies: shared(COPIES) ?? {},
      platform: call(() => herdr.window()!.platform),
      configFiles: this.configFiles,
      commands: this.commands,
      modMappings: shared("whistle.mappings") ?? {},
      props: call(() => props() ?? {}) ?? undefined,
      state: shared(STATE) ?? null,
      subscribers: shared(SUBSCRIBERS) ?? null,
      inputMode,
      sticky: inputMode !== null,
      ...(inputMode === "whistle"
        ? {
            paneNavigation: herdr.whistlePaneNavigation(),
            spaces: herdr.spaces(),
            spaceRows: shared("nix-whistle.spaces"),
            prView: shared("nix-whistle.pr-view"),
            agentRows: shared("nix-whistle.agent-rows"),
            visibleAgents: shared("nix-whistle.visible-agents"),
            selectedAgent: shared("nix-whistle.selected-agent"),
            selectedAgentRow: shared("nix-whistle.selected-agent-row"),
            selectedUtility: shared("nix-whistle.selected-utility"),
            spaceGroups: shared("nix-whistle.space-groups"),
            project: shared("nix-whistle.project"),
            foldedProjects: shared("nix-whistle.folded-projects") ?? [],
            spaceHover: shared("nix-whistle.space-hover"),
            tabHover: shared("nix-whistle.tab-hover"),
          }
        : {}),
    };
  }

  // One input through the core: the new model and its effects carried out. A command Herdr
  // refused goes back to the core, which raises an event for it.
  feed(input: Input) {
    const world = this.world(input);
    if ((this.sticky && !world.sticky) || (world.inputMode === "type" && this.model.mode === "whistle")) {
      this.model = start();
    }
    this.sticky = world.sticky;
    const out = step(this.model, input, world);
    // A stationary pointer must not override subsequent navigation, even at a list boundary.
    if ("key" in input || input.command || input.terminalSelected) {
      if (world.spaceHover) {
        setShared("nix-whistle.space-hover", null);
      }
      if (world.tabHover) {
        setShared("nix-whistle.tab-hover", null);
      }
    }
    this.model = out.model;
    if (world.sticky && this.model.mode !== world.inputMode) {
      herdr.whistleInputMode(this.model.mode === "whistle");
    }
    for (const e of out.effects) {
      this.carry(e);
    }
    for (const f of this.failed.splice(0)) {
      this.feed(f);
    }
    return out;
  }

  // One effect (step.js lists the closed set).
  carry(e: Effect) {
    if ("run" in e) {
      // Herdr's run() returns null on a command it refuses and shows its own error toast (issue
      // #35); it doesn't throw. The catch only guards a later Herdr that throws: then the core
      // raises command-failed for { ran, ok: false }.
      try {
        run(e.run, e.args ?? {});
      } catch (error) {
        this.failed.push({ ran: e.run, ok: false, error: String((error as Error)?.message ?? error) });
      }
    } else if ("focusAnchor" in e) {
      if (!this.sticky) {
        this.handle.focus();
      }
    } else if ("setShared" in e) {
      // Native pane frames paint the same range as the headers. The cursor
      // stays visible even when Space excludes it from the close selection.
      const state = e.setShared === STATE ? (e.value as WhistleState) : undefined;
      const visual = state?.visual;
      if (visual?.kind === "pane") {
        const paneOutlines = Object.fromEntries(selectedRows(visual).map((id) => [id, VISUAL_SECONDARY]));
        paneOutlines[visual.rows[visual.cursor]] = VISUAL_ACCENT;
        setShared(STATE, { ...state, paneOutlines });
      } else {
        setShared(e.setShared, e.value);
      }
    } else if ("overlay" in e) {
      herdr.openOverlay(e.overlay);
    } else if ("write" in e && e.write === USER) {
      // The outcome goes back with the file read again, so the core sees what it wrote.
      const after = (ok: boolean, error: string | null) =>
        this.readConfig()
          .catch(() => {})
          .then(() => this.feed({ wrote: USER, ok, error }));
      writeTextFile(home(USER), e.text, e.expected).then(
        () => after(true, null),
        (error) => after(false, String((error as Error)?.message ?? error)),
      );
    } else if ("typeKey" in e) {
      exec("hc", ["keys", e.terminal, hcKey(e.typeKey)]).catch(() => {});
    }
    // Through the namespace and guarded: notify() is in every Herdr from 0.1.10 to 0.1.16 (checked), but
    // a Herdr without it, or one that throws, must leave an inert whistle quiet, not broken.
    else if ("notify" in e) {
      call(() => herdr.notify?.(e.notify));
    }
  }

  render(_cx: Context) {
    const onKey = (e: KeyEvent, cx: Context) => {
      if (this.model.mode !== "whistle") {
        return;
      }
      const name = keyName(e);
      // Caps Lock can turn Shift+letter into the lowercase character. A
      // modified press must not leave Whistle via a plain TYPE alias.
      const exitLetter = this.sticky && this.model.config?.own[name] === "type" && /^[a-z]$/.test(name);
      const modified = e.modifiers.shift || e.modifiers.function;
      const out = this.feed({ key: exitLetter && modified ? name.toUpperCase() : name });
      if (out.handled) {
        cx.stop_propagation();
      }
      cx.notify();
    };
    const feed = (input: Input) => (_e: unknown, cx: Context) => {
      this.feed(input);
      cx.notify();
    };
    return renderAnchor(this.handle, onKey)
      .on_action("nix-whistle.mode:whistle", feed({ command: "mode:whistle" }))
      .on_action("nix-whistle.switch-mode", feed({ command: "switch-mode" }))
      .on_action("whistle.select-terminal", feed({ terminalSelected: true }));
  }
}
