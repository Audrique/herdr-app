// The managed main layout sends raw keys to the anchor without transferring
// focus. Other layouts keep their focus behavior. All decisions live in step.
import type { Context, AsyncContext, KeyEvent, FocusHandle } from "gpui-kit";
import type { LayoutNode } from "../../frontend.js";
import type { Effect, Input, Model, Commands, World, Keynav } from "./model.js";
import { View } from "gpui-kit";
import {
  commands,
  checking,
  keys as hostKeys,
  notify,
  openOverlay,
  spaces,
  whistleInputMode,
  whistleKeybindings,
  whistlePaneNavigation,
  window,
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
} from "herdr";
import { blockOptions } from "./shared/desktop/host-options.js";
import { step } from "./router.js";
import { start } from "./model.js";
import { STATE, SUBSCRIBERS } from "./publication/state.js";
import { DEFAULTS, KEYS, USER } from "./bindings/composition.js";
import { nativeStrokes } from "./bindings/preferences.js";
import { desktopKeys } from "./publication/shortcuts.js";
import { keyName, hcKey } from "./shared/whistle/keys.js";
import { renderAnchor } from "./anchor.js";
import { modBlocks, entryKey, requestKey } from "./focus/fields.js";

const HOME = "mods/nix-whistle/";
const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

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
  declare keysText?: string | null;
  declare desktop: World["desktop"];
  declare sticky: boolean;

  init(_props: unknown, cx: AsyncContext) {
    this.handle = cx.focus_handle();
    this.model = start();
    this.configFiles = {};
    this.commands = commands();
    if (checking()) {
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
    const source = whistleKeybindings();
    const keys = hostKeys();
    const platform = window()?.platform ?? null;
    this.keysText = rawKeys;
    this.desktop = desktopKeys(keys, platform);
    this.configFiles = {
      defaults,
      user,
      // Only a missing document clears the bindings. A rejected edit has a problem and no text.
      bindings: source === null ? null : source.text,
      bindingsSource: source?.file,
      bindingsProblem: source?.problem,
      nativeStrokes: source ? nativeStrokes(keys, platform) : undefined,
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
    const inputMode = whistleInputMode();
    const snapshot: World = {
      shared: this.keynavShared(tree),
      now: Date.now(),
      layout: tree,
      focused: focused(),
      panes: panes(),
      anchorFocused: this.handle.is_focused(),
      // Reuse the labels until the next poll. Only command passthrough
      // needs the complete list of effective bindings.
      desktop: this.desktop,
      keys: input.command ? hostKeys() : null,
      keysText: this.keysText,
      platform: window()?.platform ?? null,
      configFiles: this.configFiles,
      commands: this.commands,
      modMappings: shared("whistle.mappings") ?? {},
      props: blockOptions(),
      state: shared(STATE) ?? null,
      subscribers: shared(SUBSCRIBERS) ?? null,
      inputMode,
      sticky: inputMode !== null,
    };
    if (inputMode === "whistle") {
      return {
        ...snapshot,
        paneNavigation: whistlePaneNavigation(),
        spaces: spaces(),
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
      };
    }
    return snapshot;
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
      whistleInputMode(this.model.mode === "whistle");
    }
    for (const e of out.effects) {
      this.carry(e);
    }
    return out;
  }

  // One effect (step.js lists the closed set).
  carry(e: Effect) {
    if ("run" in e) {
      run(e.run, e.args ?? {});
    } else if ("focusAnchor" in e) {
      if (!this.sticky) {
        this.handle.focus();
      }
    } else if ("setShared" in e) {
      setShared(e.setShared, e.value);
    } else if ("overlay" in e) {
      openOverlay(e.overlay);
    } else if ("write" in e && e.write === USER) {
      // The outcome goes back with the file read again, so the core sees what it wrote.
      const after = (ok: boolean, error: string | null) =>
        this.readConfig()
          .catch(() => {})
          .then(() => this.feed({ wrote: USER, ok, error }));
      writeTextFile(home(USER), e.text, e.expected).then(
        () => after(true, null),
        (error: unknown) => after(false, message(error)),
      );
    } else if ("typeKey" in e) {
      exec("hc", ["keys", e.terminal, hcKey(e.typeKey)]).catch(() => {});
    } else if ("notify" in e) {
      notify(e.notify);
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
      const out = this.feed({ key: exitLetter && modified ? name.toUpperCase() : name, repeat: e.is_held });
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
