import { child, parent, pr } from "./pulls";

export const ready = { mergeable: "MERGEABLE", mergeStateStatus: "CLEAN" } as const;

export const foundation = { ...parent, ...ready, state: "OPEN", headRefOid: "a" };

export const middle = { ...pr, ...ready, state: "OPEN", baseRefOid: "a", headRefOid: "b" };

export const top = { ...child, state: "OPEN", baseRefOid: "b", isDraft: true };

export const stackMembers = [middle, top, foundation];
