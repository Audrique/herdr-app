import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { otherLinks } from "../../../../defaults/mods/prs/session/links.ts";
import { place, required, view } from "../fixtures/panel.ts";
import { draft, pr, repo, store } from "../fixtures/pulls.ts";
import { expect, test } from "bun:test";

const local = { id: "s", name: "Reader", active: true, machine: null };
const owner = { id: "other", name: "Parser", active: false, machine: null };

test("a repository card names the owning session, without exposing another session's notes", () => {
  const writable = store();
  const current = new Review(writable, local.id, repo);
  const owning = new Review(writable, owner.id, repo);
  owning.associate([pr.number]);
  owning.save(pr.number, draft);
  new Review(writable, "remote", repo).associate([pr.number]);
  new Review(writable, "unrelated", "Elsewhere/Project").associate([pr.number]);
  const damaged = new Review(writable, "broken", repo);
  writable.setItem(damaged.key, "not JSON");
  new Review(writable, "hidden", repo).update(pr.number, (item) => {
    item.reason = "Hidden";
  });
  const sessions = [
    local,
    owner,
    { ...owner, id: "hidden" },
    { ...owner, id: "unrelated" },
    { ...owner, id: "broken" },
    { ...owner, id: "remote", machine: "elsewhere" },
  ];
  expect([...otherLinks(current, sessions)]).toEqual([[pr.number, [{ id: owner.id, name: owner.name }]]]);
  const { panel, actions } = view({ spaces: () => sessions });
  panel.session.checkout = current;
  panel.session.pulls = [pr];
  const list = place(panel, { kind: "list" });
  const card = panel.rows(list).find((row) => row.pr?.number === pr.number);
  expect(card?.owner).toBe("Parser");
  expect(card?.count).toBeUndefined();
  const page = place(panel, { kind: "detail", pr, parent: list });
  const rows = panel.rows(page);
  expect(JSON.stringify(rows)).not.toContain(draft.body);
  expect(current.drafts(pr.number)).toEqual([]);
  expect(rows[0].title).toBe("Resume Parser");
  expect(rows.filter((r) => r.title === "Resume Parser")).toHaveLength(1);
  const resume = required(rows[0].id);
  page.at = page.selection.reconcile(rows, page.at);
  panel.pick(page, resume, { notify() {} });
  expect(actions).toEqual([["space.select", { id: "other" }]]);
  sessions.splice(1, 1);
  panel.pick(page, resume, { notify() {} });
  expect(actions).toHaveLength(1);
  expect(owning.drafts(pr.number)).toEqual([draft]);
});
