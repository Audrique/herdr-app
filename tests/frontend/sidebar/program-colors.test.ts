import { expect, test } from "bun:test";
import { programColors } from "../../../defaults/shared/appearance/program-colors.ts";

test("program surfaces agree on legible text and dim controls", () => {
  expect(programColors("#000000")).toEqual({
    background: "#000000",
    foreground: "#ffffff",
    dim: "#c7c7c7",
    hover: "#1f1f1f",
  });
  expect(programColors("#FFFFFF")).toEqual({
    background: "#FFFFFF",
    foreground: "#000000",
    dim: "#383838",
    hover: "#e0e0e0",
  });
  expect(programColors("#757575")?.foreground).toBe("#ffffff");
  expect(programColors("#767676")?.foreground).toBe("#000000");
  expect(programColors("#00ff00")?.foreground).toBe("#000000");
  expect(programColors("#0000ff")?.foreground).toBe("#ffffff");
});

test("incomplete or absent backgrounds use the current theme", () => {
  for (const value of [null, undefined, "", "ffffff", "#abc", "#10101g", "#505050ab"]) {
    expect(programColors(value)).toBeNull();
  }
});
