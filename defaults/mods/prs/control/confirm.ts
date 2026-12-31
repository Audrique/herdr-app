import type { AsyncContext } from "gpui-kit";
import type { Detail, Draft } from "../../../types/pulls.js";
import type { Recipient } from "../review/delivery.js";
import { sameScope } from "../github/responses.js";
import { rejected } from "../github/receipts.js";
import type { Observer } from "../github/receipts.js";
import type { ReadScope } from "../github/responses.js";
import { pullKey } from "../pages/navigation.js";
import type { ReviewPanel } from "./review.js";
import type { Args, Target } from "./target.js";
import { revisions, string } from "./target.js";

export interface Outcome {
  state:
    | "preview"
    | "cancelled"
    | "failed"
    | "unconfirmed"
    | "handed-off"
    | "posted"
    | "created"
    | "appended"
    | "queued"
    | "merged"
    | "closed"
    | "partial"
    | "pending";
  detail?:
    | { recipient: string; kept: number }
    | { published: number; warning?: string }
    | { stack: number; added: number }
    | { note: string; layers: Array<{ number: number; state: string }> };
  observe?: (api: Observer) => Promise<Outcome>;
  error?: string;
}

export interface Execution {
  target: Target;
  cx: AsyncContext;
  verify: () => Promise<void>;
  dispatch: () => void;
}

export interface Proposal {
  action: string;
  pulls: Array<Detail>;
  locks: Array<string>;
  preview:
    | { url: string; drafts: Array<Draft>; recipient?: Recipient; message?: string; keepsDrafts: boolean }
    | { stack: number | null; destination: string; adding: Array<number>; tip?: number }
    | {
        method: string;
        independent: Array<{ number: number; destination: string; effect: string }>;
        warnings: Array<string>;
      }
    | {
        method: string;
        destination: string;
        scope: string;
        effect: string;
        open: Array<number>;
        warnings: Array<string>;
      };
  execute(work: Execution): Promise<Outcome>;
}

type Ticket = {
  owner: string;
  scope: ReadScope;
  expires: number;
  action: string;
  pulls: Array<ReturnType<typeof revisions>>;
  proposal?: Proposal;
  outcome: Outcome;
};

const previewTime = 5 * 60_000;
const resultTime = 30 * 60_000;

function owner({ identity, visit }: Target) {
  return JSON.stringify([visit.key, identity.space, identity.pane, identity.terminal, identity.repo, identity.branch]);
}

function available(panel: ReviewPanel, target: Target) {
  const { page } = panel;
  if (
    panel.session.checkout?.key === target.review.key &&
    page &&
    (panel.typing ||
      page.posting ||
      ["confirm", "deliver", "confirm-action", "edit", "batch", "merge"].includes(page.kind))
  ) {
    throw new Error("Finish the current review action in Desktop first.");
  }
}

async function verify(target: Target, scope: ReadScope) {
  if (!sameScope(scope, await target.api.scope())) {
    throw new Error("GitHub account or repository changed. Preview the action again.");
  }
  await target.verify();
}

function response(ticket: Ticket, token: string) {
  const { state, detail, error } = ticket.outcome;
  return {
    token,
    state,
    action: ticket.action,
    pulls: ticket.pulls,
    expires: ticket.expires,
    ...detail,
    ...(error ? { ok: false, error } : null),
  };
}

// One mounted utility owns this bounded, in-memory set. No token, review
// body or pending publication is put in shared state or restored on reload.
export class Confirmations {
  private readonly tickets = new Map<string, Ticket>();

  private expire() {
    const now = Date.now();
    for (const [id, ticket] of this.tickets) {
      if (ticket.expires <= now) {
        this.tickets.delete(id);
      }
    }
  }

  async offer(token: string, target: Target, proposal: Proposal, scope: ReadScope) {
    await verify(target, scope);
    this.expire();
    if (this.tickets.size >= 32) {
      const oldest = this.tickets.keys().next().value;
      if (oldest) {
        this.tickets.delete(oldest);
      }
    }
    const ticket: Ticket = {
      owner: owner(target),
      scope,
      proposal,
      action: proposal.action,
      pulls: proposal.pulls.map(revisions),
      expires: Date.now() + previewTime,
      outcome: { state: "preview" },
    };
    this.tickets.set(token, ticket);
    return { ...response(ticket, token), ...target.identity, viewer: scope.viewer, preview: proposal.preview };
  }

  async resolve(name: string, panel: ReviewPanel, target: Target, args: Args, cx: AsyncContext) {
    this.expire();
    const token = string(args.token, "preview token");
    const ticket = this.tickets.get(token);
    if (!ticket || ticket.owner !== owner(target)) {
      throw new Error("Unknown or expired token, or the session or checkout changed.");
    }
    if (name === "prs.result") {
      if (ticket.outcome.observe) {
        await verify(target, ticket.scope);
        try {
          ticket.outcome = await ticket.outcome.observe(target.api);
        } catch (error) {
          if (!rejected(error)) {
            throw error;
          }
          ticket.outcome = { state: "failed", error: error.message };
        }
      }
      return response(ticket, token);
    }
    const proposal = ticket.proposal;
    if (!proposal) {
      throw new Error("This preview was already used. Read prs.result.");
    }
    if (name === "prs.cancel") {
      ticket.proposal = undefined;
      ticket.outcome = { state: "cancelled" };
      return response(ticket, token);
    }
    if (name !== "prs.confirm" || args.confirm !== true) {
      throw new Error("Explicit confirmation requires confirm=true.");
    }
    // Consume first. A failed preflight, lost reply or client disconnect
    // must never turn another confirm into a replay.
    ticket.proposal = undefined;
    ticket.expires = Date.now() + resultTime;
    const keys = new Set([...proposal.locks, ...proposal.pulls.map((pr) => pullKey(target.identity.repo, pr.number))]);
    let reserved = false;
    let attempted = false;
    try {
      available(panel, target);
      for (const key of keys) {
        if (panel.sending.has(key)) {
          throw new Error("Publication already in progress.");
        }
      }
      for (const key of keys) {
        panel.sending.add(key);
      }
      reserved = true;
      const check = async () => {
        await verify(target, ticket.scope);
        available(panel, target);
      };
      await check();
      ticket.outcome = await proposal.execute({
        target,
        cx,
        verify: check,
        dispatch() {
          target.assertCurrent();
          available(panel, target);
          attempted = true;
        },
      });
    } catch (error) {
      ticket.outcome = {
        state: attempted && !rejected(error) ? "unconfirmed" : "failed",
        error: error instanceof Error ? error.message : String(error),
      };
    } finally {
      if (reserved) {
        for (const key of keys) {
          panel.sending.delete(key);
        }
      }
      if (attempted) {
        if (proposal.action !== "handoff") {
          panel.session.invalidateReads();
        }
        cx.notify();
      }
    }
    return response(ticket, token);
  }
}
