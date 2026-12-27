// Every block receives the same commands. Only the first anchor can act.
// Equal props make two anchors indistinguishable, so neither should run.
import type { JsonObject } from "../shared/json.js";
import type { LayoutNode } from "../../../frontend.js";
import type { Nav, UserConfig } from "../../../types/whistle.js";
import { fieldKey, eachNode } from "./fields.js";
import { isObject } from "../shared/json.js";
export const WHISTLE = "nix-whistle";

interface BlockProps extends JsonObject {
  nav?: Nav;
  enabled?: boolean;
}
interface Block {
  id: string;
  props: JsonObject;
}

export const DIRS = ["left", "down", "up", "right"];
const KNOWN = new Set(["mappings", "keys", "mods", "enabled", "nav"]);

// Every block id in the layout.
function ids(layout: LayoutNode) {
  const out = new Set<string>();
  eachNode(layout, (n) => {
    if (n.id) {
      out.add(n.id);
    }
  });
  return out;
}

// This copy's blocks in the layout: [{ id, props }], in layout order.
function blocks(layout: LayoutNode) {
  const out: Array<Block> = [];
  eachNode(layout, (n) => {
    const c = n.content;
    if (c?.mod === WHISTLE) {
      out.push({ id: n.id, props: isObject(c.props) ? c.props : {} });
    }
  });
  return out;
}

// nav as written: { "<block id>": { "<direction>": "<block id>" } }, checked.
function readNav(nav: unknown, known: Set<string>, problem: (problem: string) => void) {
  if (!isObject(nav)) {
    problem('nav should be an object: { "<block id>": { "<direction>": "<block id>" } }');
    return {};
  }
  const out: Nav = {};
  for (const [from, moves] of Object.entries(nav)) {
    if (!known.has(from)) {
      problem(`nav › ${from}: no block ${from} in this layout`);
      continue;
    }
    if (!isObject(moves)) {
      problem(`nav › ${from}: should be an object of directions`);
      continue;
    }
    for (const [dir, to] of Object.entries(moves)) {
      const at = `nav › ${from} › ${dir}`;
      if (!DIRS.includes(dir)) {
        problem(`${at}: unknown direction (${DIRS.join(", ")})`);
      } else if (typeof to !== "string") {
        problem(`${at}: should be a block id`);
      } else if (!known.has(to)) {
        problem(`${at}: no block ${to} in this layout`);
      } else {
        (out[from] ??= {})[dir] = to;
      }
    }
  }
  return out;
}

function roles(layout: LayoutNode) {
  const all = blocks(layout);
  const byKey = new Map<string, Array<Block>>();
  for (const b of all) {
    const k = fieldKey(WHISTLE, b.props);
    byKey.set(k, [...(byKey.get(k) ?? []), b]);
  }
  const group = [...byKey.values()].find((g) => g.length > 1);
  if (group) {
    return { runs: undefined, extra: [], twins: group.map((b) => b.id) };
  }
  return { runs: all[0], extra: all.slice(1), twins: null };
}

export function anchor(layout: LayoutNode, props: JsonObject | undefined) {
  const { runs, twins } = roles(layout);
  if (twins) {
    return {
      problem: `Whistle blocks ${names(twins)} have the same props, so whistle can't tell which one runs`,
      fix: "Keep one.",
    };
  }
  return runs && (!props || fieldKey(WHISTLE, runs.props) === fieldKey(WHISTLE, props)) ? "active" : "inactive";
}

export function blockProps(layout: LayoutNode) {
  const problems: Array<string> = [];
  const problem = (d: string) => {
    if (!problems.includes(d)) {
      problems.push(d);
    }
  };
  const known = ids(layout);
  const props: BlockProps = {};
  const { runs, extra } = roles(layout);
  for (const [k, v] of Object.entries(runs?.props ?? {})) {
    if (!KNOWN.has(k)) {
      problem(`${k}: not a whistle block prop`);
      continue;
    }
    if (v === undefined) {
      continue;
    }
    if (k === "enabled" && typeof v !== "boolean") {
      problem("enabled should be true or false");
    } else if (k === "nav") {
      props.nav = readNav(v, known, problem);
    } else {
      props[k] = v;
    }
  }
  if (runs) {
    for (const b of extra) {
      problem(`${b.id}: a second whistle block, left out; ${runs.id} runs whistle`);
    }
  }
  return { props, problems };
}

const names = (all: Array<string>) =>
  all.length > 1 ? `${all.slice(0, -1).join(", ")} and ${all.at(-1)}` : (all[0] ?? "");

// whistle.json's `enabled` over the layout's props: { settings, problems }.
// settings: { enabled, nav }.
export function settings(props: BlockProps, user: UserConfig | undefined) {
  const problems = [];
  let enabled = props.enabled ?? true;
  if (user?.enabled !== undefined) {
    if (typeof user.enabled === "boolean") {
      enabled = user.enabled;
    } else {
      problems.push("enabled should be true or false");
    }
  }
  return { settings: { enabled, nav: props.nav ?? {} }, problems };
}
