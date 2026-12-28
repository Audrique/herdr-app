import type { LayoutNode } from "../../frontend.js";
import { visibleMod } from "./shared/desktop/visibility.js";

export const shown = (node: LayoutNode | undefined) => visibleMod(node, "browser", "nix-browser");

const local = /^(localhost|127\.0\.0\.1|\[::1\])$/i;

// The host checks all submitted addresses again, including routed links.
export function webAddress(value: string) {
  const text = value.trim();
  if (/[\s\\\p{Cc}]/u.test(text)) {
    return;
  }
  const match = /^(https?:\/\/)?(\[[0-9a-f:]+\]|[\p{L}\p{N}_.-]+)(?::(\d{1,5}))?([/?#].*)?$/iu.exec(text);
  if (!match) {
    return;
  }
  const [, scheme, host, port] = match;
  if (port && (Number(port) < 1 || Number(port) > 65_535)) {
    return;
  }
  if (scheme) {
    return text;
  }
  if (local.test(host) || host === "0.0.0.0" || host.endsWith(".localhost")) {
    return `http://${text}`;
  }
  if (!host.includes(".") && !port && !host.startsWith("[")) {
    return;
  }
  return `https://${text}`;
}
