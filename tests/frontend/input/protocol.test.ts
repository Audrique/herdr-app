import { expect, test } from "bun:test";
import { ANY_TIME, KEPT_INERT, parseCommand } from "../../../defaults/addons/nix-whistle/bindings/commands";
import { eventsSince, fieldKey } from "../../../defaults/shared/whistle/protocol";

test("the parser preserves the rest of the payload and assigns availability from the grammar", () => {
  expect(parseCommand("field:agent:12")).toEqual({ name: "field", arg: "agent:12", when: undefined });
  expect(parseCommand("mode:whistle")).toMatchObject({ name: "mode", arg: "whistle" });
  expect(parseCommand("resize:12.5")).toMatchObject({ name: "resize", arg: 12.5 });
  expect(parseCommand("off")).toEqual({ name: "off", when: ANY_TIME });
  expect(parseCommand('subscribe:{"mod":"chat","kinds":["input:text"]}')).toEqual({
    name: "subscribe",
    arg: { mod: "chat", kinds: ["input:text"] },
    when: KEPT_INERT,
  });
});

test("unknown commands, extra arguments and malformed payloads produce no command", () => {
  for (const raw of [
    null,
    {},
    "__proto__",
    "toString",
    "",
    "off:",
    "first:bad",
    "mode",
    "mode:edit",
    "toggle:",
    "resize:-1",
    "resize:1e400",
    'resize:"6"',
    "subscribe:{",
    "subscribe:null",
    'subscribe:{"mod":"chat","groups":[1]}',
    'keep-mapping:{"mod":"chat","keys":[""]}',
  ]) {
    expect(parseCommand(raw)).toBeNull();
  }
});

test("a field key ignores nested object order but preserves array order and mod identity", () => {
  const key = fieldKey("sidebar", { x: 1, items: [{ z: 2, a: 1 }, "end"] });
  expect(key).toBe('sidebar {"items":[{"a":1,"z":2},"end"],"x":1}');
  expect(fieldKey("sidebar", { items: [{ a: 1, z: 2 }, "end"], x: 1 })).toBe(key);
  expect(fieldKey("sidebar", { items: ["end", { a: 1, z: 2 }], x: 1 })).not.toBe(key);
  expect(fieldKey("another", {})).not.toBe(fieldKey("sidebar", {}));
});

const first = { seq: 4, kind: "move", groups: ["navigation"], text: "Next item" };
const last = { seq: 5, kind: "enter", groups: ["input"], text: "Enter" };
const feed = { v: 1, events: [first, last] };

test("the cursor advances past filtered events and counts dropped sequence numbers", () => {
  const read = eventsSince(feed, 1, { groups: ["navigation"] });
  expect(read).toEqual({ events: [first], last: 5, missed: 2 });
  expect(eventsSince(feed, read.last)).toEqual({ events: [], last: 5, missed: 0 });
  expect(eventsSince(feed, 4, (event) => event.kind === "enter").events).toEqual([last]);
});

test("a restarted feed resets the cursor while incompatible or empty feeds leave it alone", () => {
  expect(eventsSince(feed, 10)).toEqual({ events: feed.events, last: 5, missed: 0 });
  for (const unreadable of [null, { ...feed, v: 2 }, { v: 1, events: [] }]) {
    expect(eventsSince(unreadable, 10)).toEqual({ events: [], last: 10, missed: 0 });
  }
});
