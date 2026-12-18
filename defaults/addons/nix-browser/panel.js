// Match layout.visible_blocks: hiding any ancestor or selecting another stack
// child must retire this preview, even if its View is still alive.
export function shown(node) {
  if (!node || node.hidden) return false;
  if (node.type === "block") return node.id === "browser" && node.content?.mod === "nix-browser";
  const children = node.children ?? [];
  if (node.type === "stack")
    return shown(children.find((c) => !c.hidden && c.id === node.active) ?? children.find((c) => !c.hidden));
  return children.some(shown);
}

// QuickJS has no browser URL global. Keep the address grammar deliberately
// narrow here; the helper independently parses and pins the actual origin.
export function address(value) {
  const text = value.trim();
  if (text.length > 4096 || /[\s\\\p{Cc}]/u.test(text)) return;
  const match = /^(https?:\/\/)?(localhost|127\.0\.0\.1|\[::1\]):([1-9]\d{0,4})([/?#].*)?$/i.exec(text);
  if (!match || Number(match[3]) > 65535) return;
  const [, scheme = "http://", host, port, path = ""] = match;
  return `${scheme.toLowerCase()}${host.toLowerCase()}:${port}${path}`;
}

export function viewport({ width, height }) {
  const scale = Math.min(1, 1280 / width, 1440 / height);
  return { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
}

function modifiers(m) {
  return (m.alt ? 1 : 0) | (m.control ? 2 : 0) | (m.platform ? 4 : 0) | (m.shift ? 8 : 0);
}

const keys = {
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

export function keyEvent(e, up) {
  const m = e.modifiers;
  const char = e.key_char || (e.key.length === 1 ? (m.shift ? e.key.toUpperCase() : e.key) : "");
  const [key, vk] = keys[e.key] ?? [char, /^[a-z0-9]$/i.test(e.key) ? e.key.toUpperCase().charCodeAt(0) : 0];
  if (!key) return;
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
export function pointer(type, e, size) {
  if (!e.bounds || !e.local_position || !size) return;
  const { width, height } = e.bounds;
  const scale = Math.min(width / size.width, height / size.height);
  if (!(scale > 0)) return;
  const axis = (pos, span, pixels) =>
    Math.min(pixels - 1, Math.max(0, Math.floor((pos - span / 2) / scale + pixels / 2)));
  const p = {
    type,
    x: axis(e.local_position.x, width, size.width),
    y: axis(e.local_position.y, height, size.height),
    modifiers: modifiers(e.modifiers),
  };
  if (type === "mouseWheel") return { ...p, deltaX: -e.delta.x / scale, deltaY: -e.delta.y / scale };
  const left = type !== "mouseMoved" || e.pressed_button === "left";
  return {
    ...p,
    button: left ? "left" : "none",
    buttons: left && type !== "mouseReleased" ? 1 : 0,
    clickCount: type === "mouseMoved" ? 0 : e.click_count || 1,
  };
}
