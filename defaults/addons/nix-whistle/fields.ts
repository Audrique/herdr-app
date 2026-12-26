// Fields: the parts of the window whistle can select in WHISTLE, found in the layout, and the
// field in a direction. Pure: it reads only the layout it is given (world.layout).
//
// A field is { block, kind, label }, plus { stock } for a stock field and { mod, key, keys }
// for a keynav field. Kinds:
//   - the terminal: each block that shows a pane;
//   - stock fields: a block of one of Herdr's own spaces, tabs or agents mods (ADR 0016);
//   - the panel frame, wrapping the selected, opted-in utility;
//   - keynav (docs/contracts/keynav.md): a utility body or a mod whose entry
//     shared("keynav.field:<fieldKey>") says v 3. `shared` is the shared state the shell read
//     ({ "<shared key>": value }); stale entries for blocks not in the layout never count.

import type { LayoutNode } from "../../frontend.js";
import type { Nav, Config, KeynavEntry, Keynav, Field } from "../../types/whistle.js";
import { canonicalKey, isChord } from "./keynames.js";
import { stackActive, utilityFor } from "./utilities.js";

export const TERMINAL = "terminal";
export const STOCK = "stock";
export const KEYNAV = "keynav";
export const PANEL = "panel";

// The stock fields: Herdr's own mods, each to the Herdr commands its moves run (ADR 0016).
// This is the one place whistle names a mod, and only Herdr's own; no config adds to it. A
// direction left out does nothing. `pick: "terminal"`: pick (and the move into the item's
// content, `right`) goes on to the terminal field; otherwise pick stays (the item is already
// shown). Utilities use keynav commands instead of stock commands.
export const STOCK_FIELDS: Record<string, Record<string, string>> = {
  spaces: { label: "Spaces", down: "space.next", up: "space.prev" },
  tabs: { label: "Tabs", right: "tab.next", left: "tab.prev" },
  agents: { label: "Agents", down: "agent.next", up: "agent.prev", pick: "terminal" },
};

// The keynav version whistle speaks (the driver's entry announces it), and what a request asks:
// "terminal" (whistle selects the terminal on the pane the field focused) or "hold" (whistle
// takes the keyboard back).
export const KEYNAV_V = 3;
export const AFTER_TERMINAL = "terminal";
export const AFTER_HOLD = "hold";
// What a request, { after: "terminal" | "hold", at }, asks: AFTER_TERMINAL | AFTER_HOLD | null
// (not a request).
export function requestOf(r: KeynavEntry | null) {
  if (!r || typeof r !== "object" || typeof r.at !== "number") {
    return null;
  }
  return r.after === AFTER_TERMINAL || r.after === AFTER_HOLD ? r.after : null;
}
export const entryKey = (key: string) => `keynav.field:${key}` as const;
export const requestKey = (key: string) => `keynav.request:${key}` as const;

// A field's key: the mod and its props, as text with object keys sorted at every depth (objects
// inside arrays too; arrays keep their order), so the driver and the mod spell the same field
// the same way (keynav.js repeats it).
const stable = (v: unknown): string => {
  if (Array.isArray(v)) {
    return `[${v.map(stable).join(",")}]`;
  }
  if (v && typeof v === "object") {
    return `{${Object.keys(v)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${stable((v as Record<string, unknown>)[k])}`)
      .join(",")}}`;
  }
  return JSON.stringify(v ?? null);
};
export const fieldKey = (mod: string, props: unknown) => `${mod} ${stable(props ?? {})}`;

// A keynav field's entry, if it is in the version this driver speaks: { v, label, keys }.
export function entryOf(shared: Keynav | null, key: string) {
  const e = shared?.[entryKey(key)];
  return e && typeof e === "object" && e.v === KEYNAV_V ? e : null;
}

type Visit = (node: LayoutNode, parent: LayoutNode | null, hidden: boolean) => void;
const lookup = Symbol("Whistle input");
type Snapshot = LayoutNode & { [lookup]?: ReturnType<typeof buildIndex> };

// A single key can resolve the same fields for navigation, bindings, hints
// and publication. Keep the index only on this input's copy of the root.
// The host can reuse or edit its layout and shared state between inputs.
export function forInput(layout: LayoutNode): LayoutNode {
  if (!layout) {
    return layout;
  }
  const snapshot: Snapshot = { ...layout, [lookup]: buildIndex(layout) };
  return snapshot;
}

// Visit every node in layout order, including hidden nodes and their children.
export function eachNode(layout: Snapshot, visit: Visit) {
  const cached = layout?.[lookup];
  if (cached) {
    for (const [node, parent, hidden] of cached.order) {
      visit(node, parent, hidden);
    }
    return;
  }
  const walk = (n: LayoutNode, p: LayoutNode | null, hidden: boolean) => {
    if (!n) {
      return;
    }
    const h = hidden || Boolean(n.hidden);
    visit(n, p, h);
    for (const c of n.children ?? []) {
      walk(c, n, h);
    }
  };
  walk(layout, null, false);
}

function buildIndex(layout: LayoutNode) {
  const nodes = new Map<string, LayoutNode>(),
    parent = new Map<LayoutNode | undefined, LayoutNode | null>(),
    order: Array<Parameters<Visit>> = [];
  eachNode(layout, (n, p, hidden) => {
    if (n.id) {
      nodes.set(n.id, n);
    }
    parent.set(n, p);
    order.push([n, p, hidden]);
  });
  return { nodes, parent, order, lists: new Map<Keynav | null, Array<Field>>() };
}

const index = (layout: Snapshot) => layout?.[lookup] ?? buildIndex(layout);

// The children that show: not hidden, and only the selected one of a stack.
const kids = (n: LayoutNode) =>
  (n.children ?? []).filter((c) => !c.hidden && (n.type !== "stack" || c.id === stackActive(n)));

function shows(idx: ReturnType<typeof index>, id: string) {
  for (let n: LayoutNode | null | undefined = idx.nodes.get(id); n; n = idx.parent.get(n)) {
    const p = idx.parent.get(n);
    if (n.hidden || (p?.type === "stack" && stackActive(p) !== n.id)) {
      return false;
    }
  }
  return Boolean(idx.nodes.get(id));
}

function inside(idx: ReturnType<typeof index>, node: LayoutNode | undefined, id: string) {
  for (let n: LayoutNode | null | undefined = idx.nodes.get(id); n; n = idx.parent.get(n)) {
    if (n === node) {
      return true;
    }
  }
  return false;
}

// Every field that shows, in layout order.
function list(idx: ReturnType<typeof index>, shared: Keynav | null) {
  // A null shared state means stock fields only, even within the same input.
  const cached = idx.lists.get(shared);
  if (cached) {
    return cached;
  }
  const out: Array<Field> = [];
  for (const [id, n] of idx.nodes) {
    const c = n.content;
    if (!c || !shows(idx, id)) {
      continue;
    }
    // A view that declares a field owns navigation; stock commands are the fallback.
    const key = c.mod ? fieldKey(c.mod, c.props) : null;
    const e = key && entryOf(shared, key);
    // Herdr 0.1.20 combines its stock spaces and agents lists in sheet-side.
    const stock = c.mod === "sheet-side" ? c.props?.part : c.mod === "sheet-tabs" ? "tabs" : c.mod;
    if (c.pane) {
      out.push({ block: id, kind: TERMINAL, label: "Terminal" });
    } else if (
      // Preserve same-name opt-in for existing personal utilities.
      (c.mod === id || (c.mod && utilityFor(id)?.mod === c.mod)) &&
      c.props?.selectionField === id &&
      idx.parent.get(n)?.id === "panel-body"
    ) {
      out.push({ block: id, kind: KEYNAV, label: id, mod: c.mod, key: key!, utility: true });
    } else if (e) {
      out.push({
        block: id,
        kind: KEYNAV,
        label: typeof e.label === "string" ? e.label : c.mod,
        mod: c.mod!,
        key,
        keys: e.keys,
      });
    } else if (Object.hasOwn(STOCK_FIELDS, stock ?? "")) {
      out.push({ block: id, kind: STOCK, stock: stock!, label: STOCK_FIELDS[stock!].label });
    }
  }
  idx.lists.set(shared, out);
  return out;
}

export const fields = (layout: LayoutNode, shared: Keynav | null) => list(index(layout), shared);

// Every mod's block that shows, keynav field or not: [{ block, mod, key }]. The shell reads
// their entries and request slots from these.
export function modBlocks(layout: LayoutNode) {
  const idx = index(layout),
    out = [];
  for (const [id, n] of idx.nodes) {
    if (n.content?.mod && shows(idx, id)) {
      out.push({ block: id, mod: n.content.mod, key: fieldKey(n.content.mod, n.content.props) });
    }
  }
  return out;
}

// A keynav field's declared keys, against whistle's own keys (own: key -> action):
// { keys: { <canonical key>: <the key as the field wrote it> }, problems: [detail] }. A chord,
// a key that isn't one, or an own key is left out and named in problems.
export function declaredKeys(field: Field, own: Config["own"] | undefined, platform: string | null) {
  const keys: Record<string, string> = {},
    problems = [];
  const decl = field.keys && typeof field.keys === "object" && !Array.isArray(field.keys) ? field.keys : {};
  const who = `${field.label} (${field.mod})`;
  for (const written of Object.keys(decl)) {
    const k = canonicalKey(written, platform);
    if (!k) {
      problems.push(`${who} declares ${written}, which isn't a key`);
    } else if (isChord(k)) {
      problems.push(`${who} declares ${written}, a chord; fields declare only keys without Ctrl, Alt or Super`);
    } else if (own?.[k]) {
      problems.push(`${who} declares ${written}, ${own[k]}'s own key; it counts once you unbind ${own[k]}`);
    } else {
      keys[k] = written;
    }
  }
  return { keys, problems };
}

// Of several fields, the one used last (recent: block ids, the last first), else a terminal,
// else the first.
function preferred(all: Array<Field>, recent: Array<string>) {
  for (const b of recent ?? []) {
    const f = all.find((x) => x.block === b);
    if (f) {
      return f;
    }
  }
  return all.find((f) => f.kind === TERMINAL) ?? all[0] ?? null;
}

// The field a block names: the block itself, or the field to enter in a group of blocks (a
// stack, a column); null if none shows.
export function fieldAt(
  layout: LayoutNode,
  block: string | null | undefined,
  recent: Array<string>,
  shared: Keynav | null,
): Field | null {
  if (!block) {
    return null;
  }
  const idx = index(layout);
  const all = list(idx, shared);
  // Utilities shares the tab strip, but is a separate keyboard target.
  if (block === "utilities" && all.some((f) => f.block === "tabs" && f.stock === "tabs")) {
    const entry = entryOf(shared, block);
    if (entry) {
      return { block, kind: KEYNAV, label: entry.label, mod: "sheet-tabs", key: block };
    }
  }
  // Unlike a normal group, the inspector has a selection of its own.
  // Its visible child only receives motion after Enter or a direct click.
  if (block === "panel") {
    const child = all.find((f) => f.utility && inside(idx, idx.nodes.get(block), f.block));
    if (child) {
      return { block, kind: PANEL, child: child.block };
    }
  }
  const node = idx.nodes.get(block);
  return (
    all.find((f) => f.block === block) ??
    (node
      ? preferred(
          all.filter((f) => inside(idx, node, f.block)),
          recent,
        )
      : null)
  );
}

// The terminal to fall back on: the one used last, else the first.
export const terminal = (layout: LayoutNode, recent: Array<string>) =>
  preferred(
    fields(layout, null).filter((f) => f.kind === TERMINAL),
    recent,
  );

// The field in a direction ("left", "down", "up", "right") from the block `from`: the
// layout's rows and columns, entering a group at the field used last. nav (the whistle block's
// prop, { "<block id>": { "<direction>": "<block id>" } }) goes over that for `from` and the
// groups around it, the nearest first; a block it names with no field showing is no move.
export function neighbour(
  layout: LayoutNode,
  from: string,
  dir: string,
  recent: Array<string>,
  shared: Keynav | null,
  nav: Nav = {},
) {
  const idx = index(layout);
  const all = list(idx, shared);
  for (let n: LayoutNode | null | undefined = idx.nodes.get(from); n; n = idx.parent.get(n)) {
    const to = n.id && nav?.[n.id]?.[dir];
    if (to) {
      return fieldAt(layout, to, recent, shared);
    }
  }
  const axis = dir === "left" || dir === "right" ? "row" : "column";
  const d = dir === "right" || dir === "down" ? 1 : -1;
  for (let n: LayoutNode | null | undefined = idx.nodes.get(from); n; n = idx.parent.get(n)) {
    const p = idx.parent.get(n);
    if (p?.type !== axis) {
      continue;
    }
    const row = kids(p);
    for (let i = row.indexOf(n) + d; i >= 0 && i < row.length; i += d) {
      const there = all.filter((f) => inside(idx, row[i], f.block));
      if (there.length) {
        return preferred(there, recent);
      }
    }
  }
  return null;
}

// Whether the layout has a block with this id, and whether it shows.
export const has = (layout: LayoutNode, id: string) => index(layout).nodes.has(id);
export const showing = (layout: LayoutNode, id: string) => shows(index(layout), id);

// What it takes to show a block: [{ show: id } | { stack, child }], outermost first: each hidden
// node on its way shown, each stack on its way switched to it.
export function reveal(layout: LayoutNode, id: string) {
  const idx = index(layout),
    out = [];
  for (let n: LayoutNode | null | undefined = idx.nodes.get(id); n; n = idx.parent.get(n)) {
    const p = idx.parent.get(n);
    if (n.hidden) {
      out.unshift({ show: n.id });
    }
    if (p?.type === "stack" && stackActive(p) !== n.id) {
      out.unshift({ stack: p.id, child: n.id });
    }
  }
  return out;
}

// The node to hide to take a block away: the block, or the stack or lone-child group it fills
// (so no empty group stays behind), never the layout's root.
export function hideTarget(layout: LayoutNode, id: string) {
  const idx = index(layout);
  let n: LayoutNode | null | undefined = idx.nodes.get(id);
  for (
    let p = idx.parent.get(n);
    p && idx.parent.get(p) && (p.type === "stack" || kids(p).length <= 1);
    p = idx.parent.get(n)
  ) {
    n = p;
  }
  return n?.id ?? null;
}

// Whether the block `id` is the node `outer` or inside it.
export function within(layout: LayoutNode, outer: string, id: string) {
  const idx = index(layout);
  const node = idx.nodes.get(outer);
  return Boolean(node) && inside(idx, node, id);
}

// The terminal to fall back on outside the block `away` (about to go): the one used last, else
// the first.
export const terminalOutside = (layout: LayoutNode, away: string, recent: Array<string>) =>
  preferred(
    fields(layout, null).filter((f) => f.kind === TERMINAL && !within(layout, away, f.block)),
    recent,
  );
