import type { hc } from "herdr";
import type { Machine } from "../../../types/settings.js";
import { checkCore, coreIssue, listMachines } from "../shared/desktop/machines.js";

export const shellArg = (target: string) =>
  /^[a-z0-9_@%+=:,./-]+$/i.test(target) ? target : "'" + target.replaceAll("'", String.raw`'\''`) + "'";

type Attempt =
  | { kind: "adding" | "confirmed"; command?: never; message?: never }
  | { kind: "error"; command?: string; message: string };

function failure(target: string, error: unknown): Attempt {
  const { kind, message } = coreIssue(error);
  if (
    ["hc_missing", "incompatible", "login_needed", "auth_failed", "host_key"].includes(kind) ||
    /password|passphrase|host key|permission denied|login/i.test(message)
  ) {
    const command = `hc machine add ${shellArg(target)}`;
    return {
      kind: "error",
      command,
      message: `Couldn't add ${target} here: it needs you to answer something (a password, a new host key, or installing herdr-core there). Run \`${command}\` in a terminal. \`hc machine --help\` shows the options.`,
    };
  }
  return { kind: "error", message: message || "it didn't work" };
}

export function connections(call: typeof hc, connected: (target: string, machine?: Machine) => Promise<void>) {
  const attempts = new Map<string, Attempt>();
  let added: Array<Machine> = [];
  let reading = false;
  let revision = 0;
  const machine = (target: string) => added.find((m) => m.target === target || m.name === target || m.host === target);

  async function refresh() {
    const request = ++revision;
    reading = true;
    const machines = await listMachines(call).catch(() => undefined);
    // A poll may have started before a successful add requested a newer list.
    if (request !== revision) {
      return;
    }
    reading = false;
    if (machines) {
      added = machines.filter((m) => !m.temporary && !m.network);
    }
    const ready = [];
    for (const [target, attempt] of attempts) {
      if (attempt.kind !== "confirmed" && !(attempt.command && machines && machine(target))) {
        continue;
      }
      attempts.delete(target);
      // A host alias alone is enough for display but not to run a remote command.
      ready.push(connected(target, machines && added.find((m) => m.target === target || m.name === target)));
    }
    await Promise.all(ready);
  }

  function begin(target: string) {
    const previous = attempts.get(target);
    if (!target || (previous && previous.kind !== "error")) {
      return;
    }
    attempts.set(target, { kind: "adding" });
    return async () => {
      try {
        checkCore(await call(["machine", "add", target, "--json"]));
        attempts.set(target, { kind: "confirmed" });
      } catch (error) {
        attempts.set(target, failure(target, error));
      }
      await refresh();
    };
  }

  return {
    begin,
    machine,
    refresh,
    get added() {
      return added;
    },
    status: (target: string) => attempts.get(target),
    get shouldPoll() {
      return !reading && (added.length > 0 || [...attempts.values()].some((a) => a.command));
    },
  };
}
