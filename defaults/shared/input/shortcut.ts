const lowerAscii = (text: string) => text.replaceAll(/[A-Z]/g, (letter) => letter.toLowerCase());

function formatter(mac: boolean) {
  const labels: Record<string, string> = mac
    ? { control: "⌃", alt: "⌥", shift: "⇧", platform: "⌘", function: "Fn" }
    : { control: "Ctrl", alt: "Alt", shift: "⇧", platform: "Super", function: "Fn" };
  const order = Object.keys(labels);
  const modifier = new Map([
    ["ctrl", "control"],
    ["alt", "alt"],
    ["shift", "shift"],
    ["fn", "function"],
    ["cmd", "platform"],
    ["super", "platform"],
    ["win", "platform"],
    ["secondary", mac ? "platform" : "control"],
  ]);
  const keyLabels = new Map([
    ...Object.entries(labels),
    ["escape", "Esc"],
    ["pageup", "Page Up"],
    ["pagedown", "Page Down"],
  ]);
  return (keys: string) =>
    keys
      .split(/\p{White_Space}+/u)
      .filter(Boolean)
      .map((stroke) => {
        const parts = stroke.split("-");
        const held = new Set<string>();
        let key: string | undefined;
        for (let i = 0; i < parts.length; i++) {
          const part = parts[i];
          const lower = lowerAscii(part);
          const mod = modifier.get(lower);
          if (mod) {
            held.add(mod);
          } else if (i === parts.length - 1) {
            if (/^[A-Z]$/.test(part)) {
              held.add("shift");
            }
            key = lower;
          } else if (parts[i + 1] === "" && stroke.endsWith("-")) {
            key = "-";
            break;
          } else if (parts[i + 1].length > 1 && parts[i + 1].startsWith(">")) {
            key = part;
            i++;
          } else {
            return stroke;
          }
        }
        // A modifier-only stroke presses the first held key in GPUI's priority order.
        if (key === undefined) {
          key = ["shift", "control", "alt", "platform", "function"].find((mod) => held.has(mod));
          if (key === undefined) {
            return stroke;
          }
          held.delete(key);
        }
        const first = key[Symbol.iterator]().next().value ?? "";
        const label = keyLabels.get(key) ?? first.toUpperCase() + key.slice(first.length);
        return [...order.flatMap((mod) => (held.has(mod) ? [labels[mod]] : [])), label].join(mac ? "" : " ");
      })
      .join(", ");
}

const macShortcut = formatter(true);
const desktopShortcut = formatter(false);

export function formatShortcut(keys: string | null | undefined, mac: boolean) {
  return (mac ? macShortcut : desktopShortcut)(keys ?? "");
}
