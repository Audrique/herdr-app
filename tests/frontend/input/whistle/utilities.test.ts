import { defaults } from "../../fixtures/whistle";
import { test } from "bun:test";
import assert from "node:assert/strict";
import { start } from "../../../../defaults/addons/nix-whistle/model";
import { step } from "../../../../defaults/addons/nix-whistle/router";
import { review, runs, utility, world } from "./fixtures";

test("navigation enters only the visible utility and leaves the terminal behind it alone", () => {
  for (const child of ["prs", "tasks", "automations", "browser"]) {
    const { layout, panel } = utility(child);
    const move = (field: string, key: string, direction: "right" | "down" = "right", adjacent = true) =>
      step(
        { ...start(), mode: "whistle", field },
        { key },
        { ...world, layout, paneNavigation: { pane: "p", panel: { direction, adjacent } } },
      ).model.field;
    assert.equal(move("main", "l", "right", false), "main");
    assert.equal(move("main", "l"), "panel");
    assert.equal(move("main", "j", "down"), "panel");
    assert.equal(move("panel", "h"), "main");
    assert.equal(move("panel", "k"), "utilities");
    assert.equal(move("panel", "k", "down"), "main");
    assert.equal(move("utilities", "j"), "panel");
    assert.equal(move("panel", "enter"), child);
    assert.equal(move(child, "p"), "main");
    assert.deepEqual(
      runs(child, review, { layout }).map((e) => e.run),
      child === "prs"
        ? [
            "visual",
            "comment",
            "previous-file",
            "next-file",
            "previous-hunk",
            "next-hunk",
            "browse-files",
            "merge-options",
            "review",
            "refresh",
            "back",
          ].map((key) => `prs.keynav-${key}`)
        : [],
    );
    assert.deepEqual(runs("panel", review, { layout }), []);
    assert.deepEqual(runs(child, ["/", "\\"], { layout }), []);
    for (const field of ["panel", child]) {
      assert.deepEqual(runs(field, "x", { layout }), [{ run: `sheet-tabs.close-utility:${child}:s`, args: {} }]);
      assert.deepEqual(runs(field, "x", { layout, configFiles: { defaults, user: '{"map":{"x":null}}' } }), []);
    }
    assert.deepEqual(
      runs(child, ["j", "k", "h", "l", "enter", "escape", "g", "g", "G", "ctrl-u", "ctrl-d", "i"], { layout }).map(
        (e) => e.run,
      ),
      ["down", "up", "left", "right", "pick", "cancel", "first", "last", "page-up", "page-down", "type"].map(
        (key) => `${child === "browser" ? "nix-browser" : child}.keynav-${key}`,
      ),
    );
    panel.hidden = true;
    assert.equal(move("main", "l"), "main");
  }
});
