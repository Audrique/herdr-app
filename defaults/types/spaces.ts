import type { SpaceInfo } from "herdr";
import type { Machine } from "./settings.js";

export interface Checkout {
  name: string;
  branch: string;
  ahead: number;
  behind: number;
  repo: string;
  linked: boolean;
}

export interface Session {
  w: SpaceInfo;
  i: number;
  g: Checkout | null;
}
export interface Repair {
  machine: Machine;
  removed: boolean;
  busy?: boolean;
  error?: string | null;
}

export interface Ordering {
  key: string;
  at: number;
  machines: Array<string | null>;
}
