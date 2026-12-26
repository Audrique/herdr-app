import { expect, test } from "bun:test";
import { repeatedBlocks } from "./duplicates";

test("a repeated decision is reported once at the original line numbers", () => {
  const files = new Map([
    ["a.ts", "if (active) {\n  save();\n  refresh();\n  finish();\n}"],
    ["b.ts", "// comment\n\nif (active) {\nsave();\n// after saving\nrefresh();\nfinish();\n}"],
  ]);
  expect(repeatedBlocks(files, 3)).toEqual([["a.ts:1", "b.ts:3"]]);
  files.set("b.ts", "if (active) {\n  save();\n  expire();\n  finish();\n}");
  expect(repeatedBlocks(files, 3)).toEqual([]);
});

test("copies in one file are visible, repeated punctuation and comments alone are ignored", () => {
  const code = "// save()\n{\napply();\nfinish();\n}\n";
  expect(repeatedBlocks([["a.rs", code + code]], 2)).toEqual([["a.rs:3", "a.rs:8"]]);
  expect(repeatedBlocks([["a.rs", "// save()\n}\n// save()\n}\n"]], 2)).toEqual([]);
});
