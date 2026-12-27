import type { Terminal } from "../../../frontend.js";
import type { AgentInfo, Status } from "herdr";
import { liveFamilies } from "../shared/desktop/terminal-tree.js";

export type Agent = AgentInfo & { displayName?: string };
export interface Child {
  terminal: Terminal;
  status: Status;
  lines: Array<string>;
}
interface Item {
  agent: Agent;
  children: Array<Child>;
  changedAt: number;
  state: Status;
}
export interface Group {
  id: string;
  label: string;
  members: Array<Item>;
  state?: Status | null;
}

const rank = { blocked: 4, done: 3, working: 2, idle: 1 };
export const urgency = (status: Status | null) => (status ? rank[status] : 0);
const sections = { blocked: "Needs you", done: "Done", working: "Working", idle: "Idle" };

export function helperStatus(
  { address, status }: Pick<Terminal, "address" | "status">,
  listed: ReadonlyMap<string, Status>,
) {
  return listed.get(address) ?? (status === "error" ? "blocked" : status === "done" ? "idle" : status);
}

export function agentGroups(
  list: Array<Agent>,
  all: Array<Terminal>,
  changes: ReadonlyMap<string, { at: number }>,
  byPriority: boolean,
  rail: boolean,
) {
  const listed = new Map(list.map((a) => [a.address, a.status]));
  const descendants = liveFamilies(all);
  const nested = new Set<string>();
  const items = list.map((agent) => {
    let state = agent.status;
    const children = descendants(agent.address).map(({ terminal, lines }) => {
      nested.add(terminal.address);
      const status = helperStatus(terminal, listed);
      // A kept helper displays its own Done mark without promoting its parent.
      const candidate = status === "done" ? "idle" : status;
      if (urgency(candidate) > urgency(state)) {
        state = candidate;
      }
      return { terminal, lines, status };
    });
    return { agent, children, state, changedAt: changes.get(agent.address)?.at ?? 0 };
  });
  const top = items.filter(({ agent }) => rail || agent.pinned || !nested.has(agent.address));
  if (byPriority) {
    top.sort((a, b) => urgency(b.state) - urgency(a.state) || b.changedAt - a.changedAt || b.agent.seq - a.agent.seq);
  }
  const pinned: Group = { id: "pinned", label: "Pinned", members: [] };
  const groups = new Map<string, Group>();
  for (const item of top) {
    const { agent, state } = item;
    if (agent.pinned) {
      pinned.members.push(item);
      continue;
    }
    const id = byPriority ? `status-${state}` : `space-${agent.space}`;
    const group = groups.get(id);
    if (group) {
      group.members.push(item);
    } else {
      groups.set(id, {
        id,
        label: byPriority ? sections[state] : agent.space_name,
        members: [item],
        state: byPriority ? state : null,
      });
    }
  }
  return pinned.members.length ? [pinned, ...groups.values()] : [...groups.values()];
}
