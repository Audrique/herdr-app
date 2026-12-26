import { expect, test } from "bun:test";
import { rejects } from "node:assert/strict";
import {
  coreData,
  coreIssue,
  herdStatus,
  listMachines,
  unsupported,
} from "../../../defaults/shared/desktop/machines.ts";
import { inviteTicket, loginApproval } from "../../../defaults/mods/machine-add/invitations.ts";

const reply = (data: unknown) => ({ code: 0, stdout: JSON.stringify(data), stderr: "" });

test("discovery preserves machine identity, connection and login details", async () => {
  const ssh = {
    name: "work",
    state: "unreachable",
    why: "needs login",
    via: true,
    target: "ssh -p 2222 host",
    session: "lab",
    keeps_running_after_logout: false,
    logout_linger_user: "amy",
  };
  const network = { name: "laptop", network: true, key: "device", temporary: true, state: "connected" };
  const machines = await listMachines(async (args) => {
    expect(args).toEqual(["machine", "ls", "--json"]);
    return reply({ machines: [ssh, network] });
  });
  expect(machines[0]).toMatchObject(ssh);
  expect(machines[1]).toMatchObject(network);
  await rejects(
    listMachines(async () => reply({ machines: [{ name: "broken" }] })),
    /Invalid Core machine/,
  );
  await rejects(
    listMachines(async () => reply({})),
    /read machines/,
  );
});

test("Core failures keep the reason from JSON or plain text", () => {
  for (const [stderr, message, kind] of [
    [
      JSON.stringify({ error: { kind: "unknown_method", message: "Unsupported command" } }),
      "Unsupported command",
      "unknown_method",
    ],
    [" missing credentials\n", "missing credentials", ""],
  ]) {
    let issue;
    try {
      coreData({ code: 1, stdout: "", stderr });
    } catch (error) {
      issue = coreIssue(error);
    }
    expect(issue).toEqual({ message, kind });
    expect(unsupported(kind)).toBe(kind === "unknown_method");
  }
});

test("incomplete herd status, invitations and approval replies fail before use", () => {
  expect(() => herdStatus({})).toThrow("status");
  expect(() => herdStatus({ joined: true, members: [{ name: "missing key" }] })).toThrow("member");
  expect(herdStatus({ joined: false })).toMatchObject({ joined: false, admin: false, members: [] });
  expect(() => inviteTicket({ id: "one", expires_at: 12, admin: true })).toThrow("invitation");
  expect(() => loginApproval({ url: "file:///fixture", user_code: "example" })).toThrow("approval");
});
