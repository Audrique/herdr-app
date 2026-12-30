import type { AsyncContext } from "gpui-kit";
import { answerControlRequest, nextControlRequest } from "herdr";
import type { PullRequests } from "./read.js";
import { inspect, list, status } from "./read.js";
import type { Request } from "./target.js";
import { target } from "./target.js";

// This is the only socket receiver. It also runs while the panel is
// closed. Discovery must never show the panel or change its selection.
export class Requests {
  private readonly panel: PullRequests;

  constructor(panel: PullRequests) {
    this.panel = panel;
  }

  listen(cx: AsyncContext) {
    cx.spawn(async () => {
      for (;;) {
        const request = await nextControlRequest();
        try {
          const result = await this.execute(request);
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

  async execute({ name, args: input, deadline }: Request) {
    if (name === "prs.status") {
      return status(this.panel);
    }
    const args = input ?? {};
    const checkout = await target(args, deadline);
    let result;
    switch (name) {
      case "prs.list":
        result = await list(checkout);
        break;
      case "prs.inspect":
        result = await inspect(checkout, args);
        break;
      default:
        throw new Error("Unsupported PR request.");
    }
    await checkout.verify();
    return result;
  }
}
