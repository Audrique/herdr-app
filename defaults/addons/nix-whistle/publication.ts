// This is the write side of the shared Whistle protocol. Passive copies never
// publish over the driver or push its subscribers a second time.
import type { PublicChange, Step, Inert, Model, World } from "../../types/whistle.js";
import type { WhistleState } from "../../frontend.js";
import { fieldAt, TERMINAL, KEYNAV, PANEL, KEYNAV_V } from "./fields.js";
import { keyLabel } from "./keynames.js";
import { selectedRows, VISUAL_ACCENT, VISUAL_SECONDARY } from "./visual-lines.js";
import { visualBlocks } from "./capabilities.js";
import { groupAt } from "./config.js";
import { guideKeys, navigationKeys, welcomeKeys } from "./guide.js";
import { inert, runningCopy } from "./inert.js";
import { driverName } from "./version.js";
import { hints, config as configFacts } from "./facts.js";
import { raised, changes, pushes } from "./events.js";
import { headerFor } from "./targets.js";

// The private shared key the subscriptions are kept in, so a new copy reads them back.
export const SUBSCRIBERS = "whistle.subscribers";

// The subscriptions now: whistle.subscribers as whichever copy last wrote it, the one source of
// truth (a copy keeps no list of its own, which would go stale while another copy runs).
export const subscribersOf = (world: World) => world.subscribers ?? {};

// Inert, one Herdr notification says why, when whistle stands aside and again only when the
// reason changes, never per step. A copy doesn't post it when the whistle state already says
// that reason (world.state.inert): an earlier copy posted it (Herdr makes a new copy whenever
// the layout changes), or a twin block's copy did.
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

// The whistle state (ADR 0006): { v: 1, mode, enabled, sequence: null | { keys, group },
// pane, onTerminal, field, utilityInput?, inert }. A utility editor publishes TYPE
// without changing the terminal mode. While WHISTLE is switched off mode is also "type"; group is the
// name of the group the sequence has reached; onTerminal says the terminal is the selected field
// in WHISTLE (ADR 0015: keynav's active can't say it); field is the selected field's block id in
// WHISTLE, else null; inert is why whistle stands aside ({ problem, fix }), else null.
export function state(model: Model, world: World): WhistleState {
  const enabled = model.config?.enabled !== false;
  const keys = model.sequence ?? null;
  const group = keys?.length ? groupAt(model.config?.map, keys) : null;
  const why = inert(world);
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
    inert: why ? { problem: why.problem, fix: why.fix } : null,
  };
  if (world.sticky) {
    snapshot.sticky = true;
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
      snapshot.navigation = navigationKeys(model.config, f, world);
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

// An inert copy's step, only from the copy that would run (inert.js runningCopy): while another
// copy runs, that copy's state and feed stand. With none running: whistle-inert once per reason,
// the feed if it changed, and the whistle state, saying why it is inert, when it changed. It
// pushes nothing. As for the notification (told), whistle-inert isn't raised again when the
// whistle state already says that reason: an earlier copy, or a twin block's, raised it.
export function inertPublished(out: Step, world: World, why: Inert): Step {
  if (runningCopy(world) !== driverName(world)) {
    return out;
  }
  const said = out.model.inertRaised === why.problem || world.state?.inert?.problem === why.problem;
  const model = said
    ? { ...out.model, inertRaised: why.problem }
    : raised(
        { ...out.model, inertRaised: why.problem },
        { kind: "whistle-inert", problem: why.problem, fix: why.fix, text: why.problem },
      );
  const fed = writePublic({ ...out, model }, [feed(model)]);
  return published(fed, state(fed.model, world));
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
