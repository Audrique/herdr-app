import type { Machine, Member, HerdStatus } from "../../../../types/settings.js";

export interface SshEntry {
  machine: Machine;
  shadow: Member | undefined;
  canInvite: boolean;
}

// One SSH entry can hide a herd peer. A temporary machine must not appear
// through the peer list either. Outbound-only devices have their own section.
export function inventory(all: Array<Machine>, status: HerdStatus | null | undefined, enabled: boolean) {
  const members = enabled ? (status?.members ?? []) : [];
  const visible: Array<Machine> = [];
  const ssh: Array<SshEntry> = [];
  const unmatched: Array<Machine> = [];
  const names = new Map(members.map((member) => [member.name, member]));
  const keys = new Set(members.map((member) => member.key));
  const hidden = new Set<string>();
  for (const machine of all) {
    if (machine.temporary || (!enabled && machine.network)) {
      if (machine.key) {
        hidden.add(machine.key);
      }
      continue;
    }
    visible.push(machine);
    if (machine.network) {
      if (!machine.key || !keys.has(machine.key)) {
        unmatched.push(machine);
      }
      continue;
    }
    const shadow = machine.shadows_network ? names.get(machine.shadows_network) : undefined;
    if (shadow) {
      hidden.add(shadow.key);
    }
    ssh.push({ machine, shadow, canInvite: !shadow && enabled && Boolean(status?.admin) && !names.has(machine.name) });
  }
  return {
    visible,
    ssh,
    unmatched,
    peers: members.filter((m) => !m.is_self && m.inbound !== "nobody" && !m.blocked && !hidden.has(m.key)),
    devices: members.filter((m) => !m.is_self && m.inbound === "nobody"),
  };
}

export function sameEntry(a: SshEntry, b: SshEntry) {
  return (
    a.machine.name === b.machine.name &&
    a.machine.target === b.machine.target &&
    a.machine.key === b.machine.key &&
    a.shadow?.key === b.shadow?.key
  );
}

export function herdAddAction(status: HerdStatus | null | undefined) {
  if (!status || status.error || status.equivocated || ["removed", "equivocated"].includes(status.sync_state)) {
    return null;
  }
  if (status.joined === false) {
    return "setup";
  }
  if (
    status.joined &&
    status.admin &&
    status.sync_state === "connected" &&
    !["cut", "expired"].includes(status.relay_state)
  ) {
    return "invite";
  }
  return null;
}
