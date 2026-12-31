import { child, parent, pr } from "./pulls";

export const ready = { mergeable: "MERGEABLE", mergeStateStatus: "CLEAN" } as const;

export const foundation = { ...parent, ...ready, state: "OPEN", headRefOid: "a" };

export const middle = { ...pr, ...ready, state: "OPEN", baseRefOid: "a", headRefOid: "b" };

export const top = { ...child, state: "OPEN", baseRefOid: "b", isDraft: true };

export const stackMembers = [middle, top, foundation];

export const baseStack = { number: 42, size: 2, base: { ref: "master" } };

export const baseLayer = { ...foundation, stack: { ...baseStack, position: 1 } };

export const liveTip = { ...middle, stack: { ...baseStack, position: 2 } };
