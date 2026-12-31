import { listing } from "../fixtures/listing";
import { actionPanel } from "../fixtures/merge";
import { currentPage, visiblePage } from "../fixtures/panel";
import { rest } from "../fixtures/pulls";
import { baseLayer, liveTip } from "../fixtures/stacks";
import { expect, test } from "bun:test";

function popup() {
  const panelState = actionPanel((args) => {
    if (args.includes("PUT")) {
      hide();
      return { status: "merged", details: {} };
    }
    const layer = args[3].endsWith("/10") ? baseLayer : liveTip;
    return { ...rest(layer), stack: layer.stack };
  });
  const { panel, desktop, calls, cx, done } = panelState;
  function hide() {
    desktop.visible = false;
    desktop.active = false;
    panel.tick(cx);
    panel.syncVisit();
  }
  async function restore() {
    desktop.visible = true;
    desktop.active = true;
    panel.syncVisit();
    panel.tick(cx);
    await done();
  }
  const writes = () => calls.filter((args) => args.includes("PUT"));
  panel.session.pulls = [baseLayer, liveTip];
  const list = visiblePage(panel, "list");
  list.resume = { key: "pr:11", offset: 16 };
  const rows = panel.rows(list);
  list.at = list.selection.reconcile(
    rows,
    rows.findIndex((r) => !!r.banner),
  );
  return { ...panelState, hide, restore, writes, list };
}

test("unmapping preserves loading, method, confirmation, list and focus without dispatching", async () => {
  for (const pointer of [true, false]) {
    const { panel, desktop, list, writes, calls, cx, done, hide, restore, pick } = popup();
    if (pointer) {
      panel.pick(list, list.at, cx);
    } else {
      panel.navigate("merge-options", cx);
    }
    const menu = visiblePage(panel, "merge");
    expect(menu.loading).toBeTrue();
    hide();
    await done();
    expect(menu.loading).toBeFalse();
    expect(menu.error).toBeFalsy();
    const before = calls.length;
    await restore();
    expect(panel.page).toBe(menu);
    const rows = panel.rows(menu);
    menu.at = menu.selection.reconcile(
      rows,
      rows.findIndex((r) => r.title === "Rebase and merge…"),
    );
    const selected = menu.at;
    desktop.active = false;
    panel.tick(cx);
    hide();
    panel.navigate("pick", cx);
    await restore();
    expect(panel.page).toBe(menu);
    expect(menu.at).toBe(selected);
    expect(calls).toHaveLength(before);
    pick("Rebase and merge…");
    const confirm = visiblePage(panel, "confirm-action");
    expect(confirm.control).toBeUndefined();
    expect(panel.rows(confirm)[confirm.at].primary).toBeTrue();
    panel.navigate("last", cx);
    const target = confirm.at;
    hide();
    panel.navigate("pick", cx);
    panel.pick(confirm, target, cx);
    await restore();
    expect(panel.page).toBe(confirm);
    expect(confirm.at).toBe(target);
    expect(confirm.control).toBeUndefined();
    expect(writes()).toHaveLength(0);
    if (pointer) {
      panel.activateControl(confirm, "close", cx);
    } else {
      panel.navigate("close-popup", cx);
    }
    expect(panel.page).toBe(list);
    hide();
    await restore();
    expect(panel.page).toBe(list);
    expect(list.resume).toEqual({ key: "pr:11", offset: 16 });
    expect(writes()).toHaveLength(0);
  }
});

test("returning to a new session or git origin retires the old confirmation and explains why", async () => {
  for (const target of ["Session", "Checkout"]) {
    const { panel, pick, done, hide, restore, writes, switchSession, desktop, cx } = popup();
    pick("Stack actions…");
    await done();
    pick("Squash and merge…");
    const confirm = visiblePage(panel, "confirm-action");
    hide();
    if (target === "Session") {
      switchSession();
    } else {
      desktop.origin = "https://github.com/New/Checkout.git";
    }
    await restore();
    expect(currentPage(panel).note).toContain(target + " changed");
    panel.publish(confirm, cx);
    await done();
    expect(writes()).toHaveLength(0);
  }
});

test("a branch switch while hidden requires a fresh list even when the pane and origin are unchanged", async () => {
  const { panel, host, tick, calls } = listing();
  await tick();
  const old = currentPage(panel);
  host.active = false;
  old.nextRefresh = 0;
  await tick();
  await tick();
  expect(calls).toHaveLength(1);
  host.branch = "different";
  host.active = true;
  await tick();
  await tick();
  expect(panel.page).not.toBe(old);
  expect(currentPage(panel).note).toContain("Checkout changed");
  expect(currentPage(panel).warning).toBeTrue();
  expect(calls).toHaveLength(2);
});

test("the result of a confirmed request survives unmapping and is never sent twice", async () => {
  const { panel, pick, done, writes, restore, cx } = popup();
  pick("Stack actions…");
  await done();
  pick("Squash and merge…");
  const confirm = visiblePage(panel, "confirm-action");
  panel.navigate("last", cx);
  pick("Squash and merge");
  expect(confirm.posting).toBeTrue();
  await done();
  await restore();
  expect(panel.page).toBe(confirm);
  expect(confirm.result?.status).toBe("merged");
  panel.publish(confirm, cx);
  await done();
  expect(writes()).toHaveLength(1);
});
