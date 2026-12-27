import type { TabInfo, Program } from "herdr";

interface Lead {
  title?: string;
  program?: Partial<Program>;
  terminal?: string | null;
  address?: string;
}
interface Pane extends Lead {
  tab: string;
  focused?: boolean;
}
interface Agent extends Lead {
  tab: string;
  address: string;
  space_name: string;
  app?: string | null;
  displayName?: string;
}

export interface Caption {
  detail: string | null;
  key: string;
}

export const clean = (s: string | null | undefined) =>
  (s ?? "")
    .replace(
      /^(?:\[ [!.] \] |[✋⏳]\uFE0F?(?=\s)|(?!(?:\p{Emoji}\uFE0F|[#*]\u20E3))[^\p{L}\p{N}\p{Ps}\p{Pi}\p{Emoji_Presentation}])+/u,
      "",
    )
    .trim();

// Pi supplies “π - task - session” or just “π - session”. The icon and session are already visible.
function caption(text: string, a: Agent) {
  const session = a.space_name?.trim().toLowerCase();
  const harness = [a.program?.name, a.program?.key, a.app].map((s) => s?.toLowerCase());
  if (harness.includes("pi")) {
    harness.push("π");
  }
  const parts = text.trim().split(" - ");
  if (harness.includes(parts[0].toLowerCase())) {
    parts.shift();
    if (parts.at(-1)?.toLowerCase() === session) {
      parts.pop();
    }
  }
  const label = parts.join(" - ");
  return label.toLowerCase() === session ? "" : label;
}

export function leadPanes<T extends Pane>(panes: Array<T>) {
  const leads = new Map<string, T>();
  for (const pane of panes) {
    if (!pane.terminal) {
      continue;
    }
    const lead = leads.get(pane.tab);
    if (!lead || (!lead.program?.agent && (pane.program?.agent || (!lead.focused && pane.focused)))) {
      leads.set(pane.tab, pane);
    }
  }
  return leads;
}

function taskTitle(lead: Lead, live: string) {
  // Check paths before cleaning off a status mark, which also removes ~ and /.
  const path = /^[~/]|^[A-Za-z]:\\/.test((lead.title ?? "").replace(/^[^\p{L}\p{N}~/]+/u, ""));
  return live &&
    live !== (lead.terminal ?? lead.address) &&
    live !== lead.program?.name &&
    !path &&
    !live.includes("@") &&
    live.toLowerCase() !== lead.program?.key
    ? live
    : null;
}

export function tabLabel(tab: Pick<TabInfo, "named" | "name">, lead: Lead | undefined) {
  const program = lead?.program;
  const base = tab.named ? tab.name : (program?.name ?? "Terminal");
  if (!lead || !program?.agent || (tab.named && tab.name !== program.name)) {
    return base;
  }
  return taskTitle(lead, clean(lead.title)) ?? base;
}

export function agentLabels(
  list: Array<Agent>,
  panes: Array<Pane>,
  allTabs: Array<Pick<TabInfo, "id" | "name" | "named">>,
) {
  const leads = leadPanes(panes);
  const tabs = new Map(allTabs.map((tab) => [tab.id, tab]));
  const counts = new Map<string, number>();
  for (const a of list) {
    counts.set(a.tab, (counts.get(a.tab) ?? 0) + 1);
  }
  const labels = new Map<string, Caption>();
  const seen = new Map<string, number>();
  for (const a of list) {
    const tab = tabs.get(a.tab);
    const many = (counts.get(a.tab) ?? 0) > 1;
    const lead = many ? a : (leads.get(a.tab) ?? a);
    const live = taskTitle(lead, caption(clean(lead.title), a));
    // A deliberately named tab takes precedence even if we only display its name once.
    const named = tab?.named && (tab.name === a.space_name || caption(tab.name, a)) ? tab.name : null;
    const label = live && (many || !named) ? live : named;
    const detail = a.displayName || (label === a.space_name ? null : label);
    const key = JSON.stringify([a.space_name, a.program?.icon || a.program?.key, detail]);
    seen.set(key, (seen.get(key) ?? 0) + 1);
    labels.set(a.address, { detail, key });
  }
  for (const [address, entry] of labels) {
    if ((seen.get(entry.key) ?? 0) > 1) {
      entry.detail = entry.detail ? `${entry.detail} · ${address}` : address;
    }
  }
  return labels;
}
