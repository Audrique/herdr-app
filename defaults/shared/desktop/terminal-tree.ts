interface Entry {
  address: string;
  state: string;
  parent?: string | null;
}

// A snapshot can outlive a reparent or contain a cycle. Display each live
// helper at most once per tree. A close review must validate its own scope.
export function liveFamilies<T extends Entry>(terminals: Array<T>) {
  const families = new Map<string, Array<T>>();
  for (const terminal of terminals) {
    if (!terminal.parent || terminal.state !== "live") {
      continue;
    }
    const family = families.get(terminal.parent);
    if (family) {
      family.push(terminal);
    } else {
      families.set(terminal.parent, [terminal]);
    }
  }
  return (parent: string) => {
    const seen = new Set([parent]);
    const rows: Array<{ terminal: T; lines: Array<string> }> = [];
    function visit(address: string, lead: Array<string>) {
      const members = families.get(address) ?? [];
      for (const [i, terminal] of members.entries()) {
        if (seen.has(terminal.address)) {
          continue;
        }
        seen.add(terminal.address);
        const last = i === members.length - 1;
        rows.push({ terminal, lines: [...lead, last ? "└" : "├"] });
        visit(terminal.address, [...lead, last ? "" : "│"]);
      }
    }
    visit(parent, []);
    return rows;
  };
}
