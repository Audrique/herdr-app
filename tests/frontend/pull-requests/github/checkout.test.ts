import { linkNumber } from "../../../../defaults/mods/prs/github/client.ts";
import { origin } from "../../../../defaults/shared/projects/checkout.ts";
import { pr, repo } from "../fixtures/pulls";
import { expect, test } from "bun:test";

test("only GitHub.com origins with unambiguous owner/repo paths", () => {
  for (const prefix of ["git@github.com:", "ssh://git@github.com/", "https://github.com/"]) {
    expect(origin(`${prefix}${repo}.git\n`)).toBe(repo);
  }
  for (const url of [
    "/local/repo",
    "https://github.com.evil/a/b",
    "https://github.com/a/..",
    "https://github.com/a/b?q",
    "git@github.com:a/b/c",
  ]) {
    expect(() => origin(url)).toThrow();
  }
});

test("link only exact same-origin pull URLs or positive safe numbers", () => {
  for (const value of ["11", " #11 ", pr.url, pr.url.toUpperCase()]) {
    expect(linkNumber(value, repo)).toBe(11);
  }
  for (const value of [
    "0",
    "#01",
    "1.5",
    "1e2",
    "9007199254740992",
    "--repo",
    `${pr.url}?a`,
    "https://github.com/x/y/pull/11",
    pr.url.replace("pull", "issues"),
  ]) {
    expect(() => linkNumber(value, repo)).toThrow();
  }
});
