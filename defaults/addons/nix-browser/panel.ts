import { visibleMod } from "./shared/desktop/visibility.js";
import type { PreviewState } from "../../types/browser.js";
import { isObject } from "./shared/json.js";

import type { KeyEvent, ScrollWheelEvent, MouseButtonEvent, MouseMoveEvent, Size, Modifiers } from "gpui-kit";
import type { LayoutNode } from "../../frontend.js";

export function readPreviewState(text: string): PreviewState {
  const value: unknown = JSON.parse(text);
  if (!isObject(value)) {
    throw new Error("Missing preview state");
  }
  const { live, seq, frame, url, error, size } = value;
  if (
    typeof live !== "boolean" ||
    typeof seq !== "number" ||
    !Number.isSafeInteger(seq) ||
    seq < 0 ||
    typeof frame !== "number" ||
    !Number.isSafeInteger(frame) ||
    frame < 0 ||
    typeof url !== "string" ||
    typeof error !== "string"
  ) {
    throw new Error("Invalid preview state");
  }
  const state = { live, seq, frame, url, error };
  if (!frame && size === undefined) {
    return state;
  }
  if (
    !isObject(size) ||
    typeof size.width !== "number" ||
    typeof size.height !== "number" ||
    !(size.width > 0 && size.width <= 1280 && size.height > 0 && size.height <= 1440)
  ) {
    throw new Error("Invalid preview size");
  }
  return { ...state, size: { width: size.width, height: size.height } };
}

export type PointerEvent = MouseButtonEvent | MouseMoveEvent | ScrollWheelEvent;

export const shown = (node: LayoutNode | undefined) => visibleMod(node, "browser", "nix-browser");

// QuickJS has no URL global. Accept explicit loopback ports or dotted DNS
// names (not IP literals or ambiguous numeric host spellings). The helper
// independently parses Chrome's URLs and checks actual connection addresses.
const local = /^(localhost|127\.0\.0\.1|\[::1\])$/i;

export function address(value: string) {
  const text = value.trim();
  if (text.length > 4096 || /[\s\\\p{Cc}]/u.test(text)) {
    return;
  }
  const match = /^(https?:\/\/)?([a-z0-9.-]+|\[::1\])(?::([1-9]\d{0,4}))?([/?#].*)?$/i.exec(text);
  if (!match) {
    return;
  }
  const [, scheme, name, port, path = ""] = match;
  const host = name.toLowerCase();
  if (local.test(host)) {
    if (!port || Number(port) > 65_535) {
      return;
    }
    return `${scheme?.toLowerCase() ?? "http://"}${host}:${port}${path}`;
  }
  if (
    host.length > 253 ||
    !/\.[a-z]{2,}$/.test(host) ||
    /\.(localhost|local|internal|home\.arpa)$/.test(host) ||
    !host.split(".").every((label) => /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/.test(label)) ||
    (port && port !== "80" && port !== "443")
  ) {
    return;
  }
  return `${scheme?.toLowerCase() ?? "https://"}${host}${port ? `:${port}` : ""}${path}`;
}

// Only explicit Go can cross this boundary, by starting a new helper. Keep
// history across ordinary web origins, but never across local origins.
export function sessionKey(url: string) {
  const match = /^https?:\/\/(\[::1\]|[^:/?#]+)(?::\d+)?/.exec(url);
  if (!match) {
    throw new Error("Preview address required");
  }
  const [origin, host] = match;
  return local.test(host) ? origin : "web";
}

export function viewport({ width, height }: Size) {
  const scale = Math.min(1, 1280 / width, 1440 / height);
  return { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
}

function modifiers(m: Modifiers) {
  return (m.alt ? 1 : 0) | (m.control ? 2 : 0) | (m.platform ? 4 : 0) | (m.shift ? 8 : 0);
}

const keys: Record<string, [string, number]> = {
  backspace: ["Backspace", 8],
  tab: ["Tab", 9],
  enter: ["Enter", 13],
  escape: ["Escape", 27],
  space: [" ", 32],
  pageup: ["PageUp", 33],
  pagedown: ["PageDown", 34],
  end: ["End", 35],
  home: ["Home", 36],
  left: ["ArrowLeft", 37],
  up: ["ArrowUp", 38],
  right: ["ArrowRight", 39],
  down: ["ArrowDown", 40],
  insert: ["Insert", 45],
  delete: ["Delete", 46],
};

export function keyEvent(e: KeyEvent, up: boolean) {
  const m = e.modifiers;
  const char = e.key_char || (e.key.length === 1 ? (m.shift ? e.key.toUpperCase() : e.key) : "");
  const [key, vk] = keys[e.key] ?? [char, /^[a-z0-9]$/i.test(e.key) ? e.key.toUpperCase().charCodeAt(0) : 0];
  if (!key) {
    return;
  }
  const text =
    up || m.control || m.alt || m.platform ? "" : key === "Enter" ? "\r" : key === " " ? " " : keys[e.key] ? "" : char;
  const code = /^[a-z]$/i.test(e.key) ? `Key${e.key.toUpperCase()}` : e.key === "space" ? "Space" : key;
  return {
    type: up ? "keyUp" : text ? "keyDown" : "rawKeyDown",
    key,
    code,
    windowsVirtualKeyCode: vk,
    text,
    modifiers: modifiers(m),
    autoRepeat: !!e.is_held,
  };
}

// GPUI image() uses Contain; a resize can briefly letterbox the old image.
export function pointer(type: string, e: PointerEvent, size: Size | undefined) {
  if (!e.bounds || !e.local_position || !size) {
    return;
  }
  const { width, height } = e.bounds;
  const scale = Math.min(width / size.width, height / size.height);
  if (!(scale > 0)) {
    return;
  }
  const axis = (pos: number, span: number, pixels: number) =>
    Math.min(pixels - 1, Math.max(0, Math.floor((pos - span / 2) / scale + pixels / 2)));
  const p = {
    type,
    x: axis(e.local_position.x, width, size.width),
    y: axis(e.local_position.y, height, size.height),
    modifiers: modifiers(e.modifiers),
  };
  if (type === "mouseWheel") {
    if (!("delta" in e)) {
      return;
    }
    return { ...p, deltaX: -e.delta.x / scale, deltaY: -e.delta.y / scale };
  }
  const left = type !== "mouseMoved" || ("pressed_button" in e && e.pressed_button === "left");
  return {
    ...p,
    button: left ? "left" : "none",
    buttons: left && type !== "mouseReleased" ? 1 : 0,
    clickCount: type === "mouseMoved" ? 0 : ("click_count" in e && e.click_count) || 1,
  };
}

// An empty field launches the profile. The native launcher checks the final
// URL again, including addresses coming from a terminal or a mod.
export function webAddress(value: string) {
  const text = value.trim();
  if (!text) {
    return "";
  }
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
