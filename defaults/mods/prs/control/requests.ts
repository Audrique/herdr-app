import type { AsyncContext } from "gpui-kit";
import { answerControlRequest, nextControlRequest } from "herdr";
import { Confirmations } from "./confirm.js";
import { pullAction } from "./merge.js";
import { publication } from "./publication.js";
import { editStack, inspectStack } from "./stacks.js";
import type { ReviewPanel } from "./review.js";
import { change, drafts } from "./review.js";
import { open } from "./show.js";
import { inspect, list, status } from "./read.js";
import type { Request } from "./target.js";
import { target } from "./target.js";

// This is the only socket receiver. It also runs while the panel is
// closed. Discovery must never show the panel or change its selection.
export class Requests {
  private readonly confirmations = new Confirmations();
  private readonly panel: ReviewPanel;

  constructor(panel: ReviewPanel) {
    this.panel = panel;
  }

  listen(cx: AsyncContext) {
    cx.spawn(async (task) => {
      for (;;) {
        const request = await nextControlRequest();
        try {
          const result = await this.execute(request, task);
          answerControlRequest(request.id, { version: 1, ok: true, ...result });
        } catch (error) {
          answerControlRequest(request.id, {
            version: 1,
            ok: false,
            error: error instanceof Error ? error.message : String(error),
          });
        }
      }
    });
  }

  async execute({ id, name, args: input, deadline }: Request, cx: AsyncContext) {
    if (name === "prs.status") {
      return status(this.panel);
    }
    const args = input ?? {};
    const checkout = await target(args, deadline);
    let result;
    switch (name) {
      case "prs.preview": {
        const scope = await checkout.api.scope();
        if (!scope) {
          throw new Error("Cannot verify the GitHub account and repository.");
        }
        if (args.action === "merge" || args.action === "close") {
          return this.confirmations.offer(id, checkout, await pullAction(checkout, args, scope), scope);
        }
        if (args.method !== undefined) {
          throw new Error("Only a merge accepts a method.");
        }
        const proposal =
          args.action === "create" || args.action === "append"
            ? await editStack(checkout, args)
            : await publication(checkout, args);
        return this.confirmations.offer(id, checkout, proposal, scope);
      }
      case "prs.confirm":
      case "prs.cancel":
      case "prs.result":
        return this.confirmations.resolve(name, this.panel, checkout, args, cx);
      case "prs.list":
        result = await list(checkout);
        break;
      case "prs.inspect":
        result = await inspect(checkout, args);
        break;
      case "prs.stack":
        result = await inspectStack(checkout, args);
        break;
      case "prs.open":
        result = await open(this.panel, checkout, args, cx);
        break;
      case "prs.drafts":
        result = drafts(checkout, args);
        break;
      case "prs.link":
      case "prs.unlink":
      case "prs.draft":
      case "prs.discard":
        return change(this.panel, checkout, name, args, cx);
      default:
        throw new Error("Unsupported PR request.");
    }
    await checkout.verify();
    return result;
  }
}
