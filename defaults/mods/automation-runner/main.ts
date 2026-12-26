// One zero-height main-layout owner, independent of both utility panels.
import type { AsyncContext } from "gpui-kit";
import { View, div } from "gpui-kit";
import { host } from "./automation-host.js";
import { blockOptions } from "./host-options.js";
import { Rules } from "./rules.js";
import { Runner, ready } from "./runner.js";

export default class AutomationRunner extends View {
  init(_props: unknown, cx: AsyncContext) {
    if (host.checking() || !blockOptions().background) {
      return;
    }
    const store = new Rules(host);
    const runner = new Runner(host, store);
    cx.spawn(async (cx) => {
      for (;;) {
        if (ready(host)) {
          try {
            await runner.check();
          } catch (error) {
            runner.report(error);
          }
        }
        await cx.sleep(5000);
      }
    });
    cx.spawn(async () => {
      for (;;) {
        const [action, id, revision, extra] = (await host.nextCommand()).split(":");
        if (action !== "now" || extra !== undefined || !ready(host)) {
          continue;
        }
        try {
          const { rules } = await store.read();
          const rule = rules.find((r) => r.id === id && r.revision === revision && r.trigger.kind !== "pr");
          if (!rule) {
            throw new Error("Task changed. Reopen it and try again.");
          }
          await runner.launch(rule, null, Date.now());
        } catch (error) {
          runner.report(error);
        }
      }
    });
  }
  render() {
    return div().size_full();
  }
}
