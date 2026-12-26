import type { exec, focused, PaneInfo, SpaceInfo, Status } from "herdr";

type Pane = Pick<PaneInfo, "tab" | "terminal" | "status" | "pane" | "viewport" | "focused" | "name" | "app" | "cwd"> & {
  program: Pick<PaneInfo["program"], "agent" | "name">;
};

interface DeliveryHost {
  focused(): Pick<NonNullable<ReturnType<typeof focused>>, "space" | "tab" | "shown"> | null;
  panes(): Array<Pane>;
  spaces(): Array<Pick<SpaceInfo, "id" | "active" | "machine">>;
}

export interface Recipient {
  address: string;
  pane: string;
  name: string;
  status: Status;
  cwd: string | null;
  space: string;
  tab: string;
  app: string | null;
}

// Pane enumeration follows the split tree. A later branch can be on the
// left of a wider pane above it. Use the actual visible canvas instead.
export function recipient(host: DeliveryHost): Recipient | null {
  const focus = host.focused();
  if (!focus || focus.shown || !host.spaces().some((s) => s.active && !s.machine && s.id === focus.space)) {
    return null;
  }
  const candidates = host
    .panes()
    .filter(
      (p): p is Pane & { viewport: NonNullable<PaneInfo["viewport"]>; terminal: string; status: Status } =>
        p.tab === focus.tab &&
        !!p.terminal &&
        /^t[0-9a-z]+$/.test(p.terminal) &&
        !!p.status &&
        p.program.agent &&
        !!p.viewport &&
        p.viewport.right > p.viewport.left &&
        p.viewport.bottom > p.viewport.top,
    );
  const [target] = candidates.sort(
    (a, b) =>
      b.viewport.right - a.viewport.right || Number(b.focused) - Number(a.focused) || a.viewport.top - b.viewport.top,
  );
  if (!target) {
    return null;
  }
  return {
    address: target.terminal,
    pane: target.pane,
    name: target.name || target.program.name,
    status: target.status,
    cwd: target.cwd,
    space: focus.space,
    tab: focus.tab,
    app: target.app,
  };
}

export async function sendNotes(
  target: Recipient,
  message: string,
  run: typeof exec,
  host: DeliveryHost,
): Promise<void> {
  const current = recipient(host);
  if (
    !current ||
    current.space !== target.space ||
    current.tab !== target.tab ||
    current.pane !== target.pane ||
    current.address !== target.address ||
    current.app !== target.app ||
    current.cwd !== target.cwd ||
    current.name !== target.name
  ) {
    throw new Error("The agent beside this review changed. Choose the destination again.");
  }
  // Desktop labels an unseen idle turn "done". Core checks the live status
  // at delivery, including a change after the confirmation click.
  if (current.status !== "idle" && current.status !== "done") {
    throw new Error("Wait for the selected agent to be idle. Your drafts are still here.");
  }
  const result = await run("hc", ["send", "--if", "idle", target.address, message], { timeout: 90_000 });
  if (result.code !== 0) {
    throw new Error(result.stderr.trim().slice(0, 300) || "Delivery failed. Check the agent before retrying.");
  }
}
