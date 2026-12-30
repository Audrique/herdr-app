import type { Detail } from "../../../types/pulls.js";
import type { github } from "./client.js";
import { completePrefix } from "./mutations.js";
import { stackOrder } from "./responses.js";

export type MergeSource = "card" | "visual" | "session" | "repository";

const incomplete = "Select the complete stack from its base, or review the stack in Conversation.";

export const inStackOrder = (a: Detail, b: Detail) => (a.stack?.position ?? 0) - (b.stack?.position ?? 0);

// A PR targets its open dependencies. A Visual selection is an explicit
// boundary, even when it contains just one PR. Never infer GitHub membership
// from branch names or include a layer above the target.
export async function resolveScope(
  api: Pick<ReturnType<typeof github>, "pull" | "pullApi">,
  selected: Array<Detail>,
  available: Array<Detail>,
  source: MergeSource,
) {
  const layers = [...selected].sort(inStackOrder);
  const target = layers.at(-1);
  if (!target || (source === "card" && layers.length !== 1)) {
    throw new Error("Select a pull request to merge.");
  }
  const stack = target.stack;
  if (source === "session" || source === "repository") {
    if (!stack || stack.position !== stack.size || (source === "session" && layers.length !== stack.size)) {
      throw new Error(`Incomplete stack. Only ${layers.length} of ${stack?.size} layers loaded.`);
    }
  }
  if (completePrefix(layers, target)) {
    return layers;
  }
  if (!stack || source === "session") {
    throw new Error(incomplete);
  }
  const byPosition = new Map<number, Detail>();
  for (const pr of layers) {
    if (pr.stack?.number !== stack.number || byPosition.has(pr.stack.position)) {
      throw new Error(incomplete);
    }
    byPosition.set(pr.stack.position, pr);
  }
  function include(pr: Detail) {
    if (!pr.stack || pr.stack.number !== stack?.number || (source !== "card" && pr.state !== "MERGED")) {
      throw new Error(incomplete);
    }
    byPosition.set(pr.stack.position, pr);
  }
  for (const pr of available) {
    if (pr.stack?.number !== stack.number || pr.stack.position > stack.position) {
      continue;
    }
    const selected = byPosition.get(pr.stack.position);
    if (!selected) {
      include(pr);
    } else if (selected.number !== pr.number) {
      throw new Error(incomplete);
    }
  }
  // An open-only list can omit already merged ancestors. Read the ordered
  // membership only when needed and verify the identity of every loaded PR.
  if (byPosition.size < stack.position) {
    const order = stackOrder(await api.pullApi(`stacks/${stack.number}`));
    const numbers = order.members;
    if (order.number !== stack.number || numbers?.length !== stack.size || new Set(numbers).size !== stack.size) {
      throw new Error(incomplete);
    }
    for (let position = 1; position <= stack.position; position++) {
      const number = numbers[position - 1];
      if (typeof number !== "number" || !Number.isSafeInteger(number) || number < 1) {
        throw new Error(incomplete);
      }
      if (!byPosition.has(position)) {
        include(await api.pull(number));
      }
      if (byPosition.get(position)?.number !== number) {
        throw new Error(incomplete);
      }
    }
  }
  const result = Array.from(byPosition.values()).sort(inStackOrder);
  if (!completePrefix(result, target)) {
    throw new Error(incomplete);
  }
  return result;
}
