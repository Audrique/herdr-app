import { deliveryHost, presented } from "../checkout.js";
import { checkPull } from "../github/mutations.js";
import { staleNotes } from "../pages/review/drafts.js";
import { recipient, sendNotes } from "../review/delivery.js";
import { handoff } from "../review/drafts.js";
import type { Proposal } from "./confirm.js";
import type { Args, Target } from "./target.js";
import { positive, string, verifyRevision } from "./target.js";

function beside(target: Target) {
  const agent = recipient(deliveryHost);
  if (
    !presented() ||
    !agent ||
    agent.space !== target.identity.space ||
    (agent.status !== "idle" && agent.status !== "done")
  ) {
    throw new Error("Choose a visible session with an idle agent beside the review.");
  }
  return agent;
}

export async function publication(target: Target, args: Args): Promise<Proposal> {
  const action = args.action;
  if (action !== "comment" && action !== "review" && action !== "handoff") {
    throw new Error("Expected comment, review or handoff.");
  }
  if (args.targets !== undefined) {
    throw new Error("Provide one PR number, head and base for a review action.");
  }
  if (action !== "comment" && args.id !== undefined) {
    throw new Error("Only comment accepts a single draft ID. Reviews and handoffs include every note.");
  }
  const number = positive(args.number, "PR number");
  const pr = await target.api.pull(number);
  verifyRevision(args, pr, true);
  const notes = target.review.drafts(number).filter((draft) => draft.body.trim());
  const id = action === "comment" ? string(args.id, "draft ID") : undefined;
  const drafts = id ? notes.filter((draft) => draft.id === id) : notes;
  if (!drafts.length || (id && drafts.length !== 1)) {
    throw new Error("No matching review comments. Check prs.drafts.");
  }
  if (staleNotes(pr, drafts)) {
    throw new Error("Local comments refer to an older comparison.");
  }
  const agent = action === "handoff" ? beside(target) : undefined;
  const message = agent && handoff(pr, drafts);
  return {
    action,
    pulls: [pr],
    locks: drafts.map((draft) => draft.id),
    preview: { url: pr.url, drafts, recipient: agent, message, keepsDrafts: !!agent },
    async execute({ target, cx, verify, dispatch }) {
      const { review, api } = target;
      const checkNotes = () => {
        if (id) {
          review.checkDraft(number, drafts[0]);
        } else {
          review.checkNotes(number, drafts);
        }
      };
      checkNotes();
      checkPull(pr, await api.pull(number));
      const sending = () => {
        checkNotes();
        dispatch();
      };
      if (agent && message) {
        await verify();
        beside(target);
        await sendNotes(
          agent,
          message,
          (...command) => {
            sending();
            return target.run(...command);
          },
          deliveryHost,
        );
        return { state: "handed-off", detail: { recipient: agent.address, kept: drafts.length } };
      }
      if (id) {
        await api.post(pr, drafts[0], sending, verify);
      } else {
        await api.postReview(pr, drafts, sending, verify);
      }
      // A confirmed post stays successful even if a local storage error
      // prevents cleanup. Never invite the caller to publish it twice.
      try {
        review.removePublished(number, drafts);
      } catch {
        return {
          state: "posted",
          detail: { published: drafts.length, warning: "Posted. Remove the published local notes manually." },
        };
      }
      cx.notify();
      return { state: "posted", detail: { published: drafts.length } };
    },
  };
}
