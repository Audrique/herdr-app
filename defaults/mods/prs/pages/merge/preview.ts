import type { Detail } from "../../../../types/pulls.js";
import type { mergeMethods } from "../../github/mutations.js";

// GitHub lands the open prefix in one operation. Squashing still creates
// a separate commit for each included PR. Already merged ancestors only
// participate in the membership checks.
export function mergePreview(layers: ReadonlyArray<Detail>) {
  const target = layers.at(-1);
  if (!target) {
    throw new Error("Select a pull request to merge.");
  }
  const { stack } = target;
  const destination = stack?.base.ref ?? target.baseRefName;
  const open = layers.filter((pr) => pr.state === "OPEN");
  const count = open.length;
  const suffix = count === 1 ? "" : "s";
  const pulls = `${count} PR${suffix}`;
  const kind = !stack ? "single" : stack.position === stack.size ? "stack" : "prefix";
  const scope =
    kind === "single"
      ? `PR #${target.number}`
      : kind === "stack"
        ? `Full stack · ${pulls}`
        : `Through #${target.number} · ${pulls}`;
  const effect: Record<keyof typeof mergeMethods, string> = {
    squash: `${count} squashed commit${suffix} on ${destination}`,
    merge: `${count} merge commit${suffix} on ${destination} · keep history`,
    rebase: `Replay original commits on ${destination}`,
    queue:
      count > 1
        ? `GitHub can merge into ${destination} in separate groups.`
        : `GitHub merges into ${destination} after checks pass.`,
  };
  return { kind, scope, open, pulls, destination, effect };
}
