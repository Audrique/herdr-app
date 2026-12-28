// This is the write side of the shared Whistle protocol. Passive copies never
// publish over the driver or push its subscribers a second time.
import type { PublicChange, Step, Inert, Model, World } from "../model.js";
import type { WhistleState } from "../../../types/whistle.js";
import { fieldAt, TERMINAL, KEYNAV, PANEL, STOCK, KEYNAV_V } from "../focus/fields.js";
import { keyLabel } from "../shared/whistle/keys.js";
import { selectedRows, VISUAL_ACCENT, VISUAL_SECONDARY } from "../shared/input/visual-lines.js";
import { visualBlocks } from "../modes/blocks.js";
import { groupAt } from "../bindings/composition.js";
import { headerFor, guideKeys, navigationKeys, welcomeKeys, fullscreenKey } from "./shortcuts.js";
import { hints, config as configFacts } from "./hints.js";
import { raised } from "../model.js";
import { changes, pushes } from "./events.js";

export const SUBSCRIBERS = "whistle.subscribers";

export const subscribersOf = (world: World) => world.subscribers ?? {};

// Duplicate anchors should only report a conflict once, including across redraws.
export function told(out: Step, world: World, why: Inert): Step {
  if (out.model.told === why.problem) {
    return out;
  }
  const model = { ...out.model, told: why.problem };
  if (world.state?.inert?.problem === why.problem) {
    return { ...out, model };
  }
  return {
    ...out,
    model,
    effects: [
      ...out.effects,
      { notify: { title: "Whistle stands aside", body: `${why.problem}. ${why.fix}`, level: "error" } },
    ],
  };
}

// The shared key the whistle state goes in (docs/contracts/state.md).
export const STATE = "whistle";

export function state(model: Model, world: World, why: Inert | null = null): WhistleState {
  const enabled = model.config?.enabled !== false;
  const keys = model.sequence ?? null;
  const group = keys?.length ? groupAt(model.config?.map, keys) : null;
  const input = world.sticky && enabled && !why && model.utilityInput;
  const mode = !input && !why && enabled && model.mode === "whistle" ? "whistle" : "type";
  const f = mode === "whistle" ? fieldAt(world.layout, model.field, model.recent, world.shared) : null;
  const resize = mode === "whistle" && model.resize ? model.resize.kind : null;
  const header = headerFor(model, f, world);
  const shortcut = mode === "whistle" && guideKeys(model, f, world)[0];
  const snapshot: WhistleState = {
    v: 1,
    mode,
    enabled,
    sequence: keys?.length ? { keys: [...keys], group: group?.name ?? null } : null,
    pane: model.pane ?? null,
    onTerminal: f?.kind === TERMINAL,
    field: f?.block ?? null,
    inert: why,
  };
  if (f?.kind === STOCK || f?.kind === KEYNAV) {
    snapshot.fieldLabel = f.label;
  }
  if (world.sticky) {
    snapshot.sticky = true;
    if (enabled && !why && model.fullscreen) {
      snapshot.fullscreen = model.fullscreen;
    }
    if (model.config && f && !resize && !model.visual && !model.sequence) {
      snapshot.fullscreenKey = fullscreenKey(model.config, f, world);
    }
    snapshot.utilityShortcuts = enabled && !why ? model.config?.utilityShortcuts : {};
    if (model.config && world.desktop) {
      snapshot.desktop = world.desktop;
      if (enabled && !why) {
        snapshot.welcome = welcomeKeys(model.config, world);
      }
    }
    if (
      model.config &&
      f &&
      (["spaces", "tabs", "agents", "prs"].includes(f.block) || f.kind === PANEL || f.utility || resize || model.visual)
    ) {
      snapshot.navigation = navigationKeys(model.config, f, world, model.visual);
    }
  }
  if (shortcut) {
    snapshot.shortcuts = true;
    snapshot.shortcutLabel = keyLabel(shortcut);
  }
  if (input) {
    snapshot.utilityInput = input;
  }
  if (resize) {
    snapshot.resize = resize;
  }
  if (header) {
    snapshot.spaceHint = header.hint;
  }
  if (model.visual && f?.block === visualBlocks[model.visual.kind].block) {
    const visual = model.visual;
    snapshot.visual = visual;
    if (visual.kind === "pane") {
      // The native frames follow the range, keeping even a skipped cursor visible.
      const outlines: NonNullable<WhistleState["paneOutlines"]> = {};
      for (const id of selectedRows(visual)) {
        outlines[id] = VISUAL_SECONDARY;
      }
      outlines[visual.rows[visual.cursor]] = VISUAL_ACCENT;
      snapshot.paneOutlines = outlines;
    }
  }
  return snapshot;
}

function feed(model: Model): PublicChange {
  return { setShared: "whistle.events", value: { v: 1, events: model.events ?? [] } };
}

function publicValues(model: Model, world: World): Array<PublicChange> {
  const hint = hints(model, world);
  return [
    { setShared: "whistle.hints", value: hint && { v: 1, ...hint } },
    feed(model),
    { setShared: "whistle.config", value: { v: 1, ...configFacts(model, world) } },
  ];
}

function writePublic(out: Step, changes: Array<PublicChange>): Step {
  const publicSent = { ...out.model.publicSent };
  const effects = [...out.effects];
  for (const change of changes) {
    const signature = JSON.stringify(change.value);
    if (signature !== publicSent[change.setShared]) {
      publicSent[change.setShared] = signature;
      effects.push(change);
    }
  }
  return effects.length === out.effects.length ? out : { ...out, model: { ...out.model, publicSent }, effects };
}

// A new copy inherits the last driver's state. Keep the typed snapshot on
// later ticks rather than parsing the signature we use for write deduplication.
export const statePublished = (model: Model, world: World) => model.published?.value ?? world.state ?? null;

// After a running copy's step: the changes in the whistle state since `was` raised as events
// (events.js changes), each public key that changed, the whistle state if it changed (and only
// then), and the events raised since seq `after` pushed to the subscribers that show.
export function publish(out: Step, world: World, after: number, was: WhistleState | null): Step {
  const now = state(out.model, world);
  const model = changes(was, now).reduce(raised, out.model);
  const written = published(writePublic({ ...out, model }, publicValues(model, world)), now);
  return { ...written, effects: [...written.effects, ...pushes(model, after, subscribersOf(world), world)] };
}

export function inertPublished(out: Step, world: World, why: Inert): Step {
  const said = out.model.inertRaised === why.problem || world.state?.inert?.problem === why.problem;
  const model = said
    ? { ...out.model, inertRaised: why.problem }
    : raised(
        { ...out.model, inertRaised: why.problem },
        { kind: "whistle-inert", problem: why.problem, fix: why.fix, text: why.problem },
      );
  const fed = writePublic({ ...out, model }, [feed(model)]);
  return published(fed, state(fed.model, world, why));
}

// The whistle state value written, if it isn't what was last.
function published(out: Step, value: WhistleState): Step {
  const sig = JSON.stringify(value);
  if (out.model.published?.signature === sig) {
    return out;
  }
  return {
    ...out,
    model: { ...out.model, published: { value, signature: sig } },
    effects: [...out.effects, { setShared: STATE, value }],
  };
}

// shared("keynav") = { v: 3, active }: the selected keynav field's key while in WHISTLE, else
// null. Written only when it changes (model.keynavActive: what whistle last wrote; before its
// first write, what the world says).
export function publishKeynav(out: Step, world: World): Step {
  const m = out.model;
  // Without keynav state there's no keynav field to name.
  const f =
    !m.utilityInput && m.mode === "whistle" && world.shared
      ? fieldAt(world.layout, m.field, m.recent, world.shared)
      : null;
  const want = f?.kind === KEYNAV ? f.key : null;
  const known = m.keynavActive !== undefined ? m.keynavActive : (world.shared?.keynav?.active ?? null);
  if (m.keynavActive === want && known === want) {
    return out;
  }
  const effects: Step["effects"] =
    known === want ? out.effects : [...out.effects, { setShared: "keynav", value: { v: KEYNAV_V, active: want } }];
  return { ...out, model: { ...m, keynavActive: want }, effects };
}
