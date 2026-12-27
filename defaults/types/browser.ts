// The view and the Node helper communicate only through this mailbox.
export interface Size {
  width: number;
  height: number;
}
export interface PreviewState {
  live: boolean;
  seq: number;
  frame: number;
  url: string;
  error: string;
  size?: Size;
}
export type BrowserInput =
  | { action: "open"; data: string }
  | { action: "back" | "forward" | "reload"; data?: never }
  | { action: "resize"; data: Size }
  | { action: "mouse" | "key"; data: object };
export interface Batch {
  seq: number;
  events: Array<BrowserInput>;
  size: Size;
}
