import type { SpaceInfo } from "herdr";
import { Review, trackedBy } from "../review/drafts.js";

type Session = Pick<SpaceInfo, "id" | "name" | "active" | "machine">;
export type Owner = Pick<Session, "id" | "name">;

// Return only the current repository's links. Other sessions keep their
// local notes, hidden entries and checkout state entirely separate.
export function otherLinks(review: Review, spaces: Array<Session>) {
  const links = new Map<number, Array<Owner>>();
  for (const { id, name, machine, active } of spaces) {
    if (active || machine || !name) {
      continue;
    }
    const other = new Review(review.store, id, review.repo);
    if (review.key === other.key) {
      continue;
    }
    try {
      for (const [number, item] of Object.entries(other.read())) {
        if (trackedBy(item)) {
          const key = Number(number);
          const owners = links.get(key) ?? [];
          owners.push({ id, name });
          links.set(key, owners);
        }
      }
    } catch {
      // Corrupt local notes in a different session must not block reading.
    }
  }
  return links;
}
