import { focusRows, lineTarget, resolveFocus, stepRegion } from "../../../defaults/shared/input/focus";
import { FormFocus } from "../../../defaults/shared/input/selection";
import { test, expect } from "bun:test";

test("vertical motion follows the preferred column across singletons, gaps and tied spans", () => {
  const targets = [
    { id: "right", row: 0, start: 5, end: 7 },
    { id: "wide", row: 3, start: 0, end: 9 },
    { id: "left", row: 4, start: 1, end: 4 },
    { id: "far", row: 4, start: 8, end: 9 },
  ].map((target) => ({ ...target, role: "content" as const, region: "form" }));
  const wide = resolveFocus(targets, "right", "down");
  expect(wide?.target.id).toBe("wide");
  expect(wide?.column).toBe(6);
  expect(resolveFocus(targets, "wide", "down", wide?.column)?.target.id).toBe("left");
  expect(resolveFocus(targets, "wide", "down", 7)?.target.id).toBe("far");
  expect(resolveFocus(targets, "wide", "right")).toBeUndefined();
  expect(resolveFocus(targets, "wide", "row-start", wide?.column)?.column).toBe(6);
  expect(resolveFocus(targets, "missing", "first")).toBeUndefined();
});

test("only explicit traversal crosses regions and restores a surviving ID", () => {
  const targets = [...focusRows([["a", "b"]], "tabs"), ...focusRows([["one"], ["two"]], "body")];
  const saved = new Map([
    ["tabs", "b"],
    ["body", "gone"],
  ]);
  expect(stepRegion(targets, "body", 1, saved)?.id).toBe("b");
  expect(stepRegion(targets, "tabs", -1, saved)?.id).toBe("one");
  expect(stepRegion([], "tabs", 1, saved)).toBeUndefined();
  expect(resolveFocus(targets, "two", "down")).toBeUndefined();
  expect(resolveFocus(targets, "b", "down")).toBeUndefined();
  expect(resolveFocus(targets, "one", "row-end")?.target.id).toBe("one");
  expect(resolveFocus(targets, "a", "row-end")?.target.id).toBe("b");
  expect(lineTarget(["a", "b"], 0, "left", true)).toBeUndefined();
  expect(lineTarget(["a", "b"], 0, "right")).toBeUndefined();
});

test("dialog fields remember the selected button column across a full-width input", () => {
  const form = new FormFocus();
  const rows = [["name"], ["cancel", "submit"]];
  expect(form.move(rows, "name", "down")).toBe("submit");
  expect(form.move(rows, "submit", "left")).toBe("cancel");
  expect(form.move(rows, "cancel", "up")).toBe("name");
  expect(form.move(rows, "name", "down")).toBe("cancel");
  expect(form.move(rows, "cancel", "left")).toBe("cancel");
  expect(form.move(rows, "cancel", "row-end")).toBe("submit");
  expect(form.move(rows, "submit", "next")).toBe("name");
});
