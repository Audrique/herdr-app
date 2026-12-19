// One zero-height main-layout owner, independent of both utility panels.
import { View, div } from "gpui-kit";
import * as host from "herdr";
import { Rules } from "./rules.js";
import { Runner } from "./runner.js";

export default class AutomationRunner extends View {
  init(_props, cx) {
    if (host.checking() || !host.props()?.background) return;
    const store = new Rules(host);
    const runner = new Runner(store);
    cx.spawn(async (cx) => {
      for (;;) {
        if (host.shared("layout") === "main" && host.machines().some((m) => !m.name && m.layout === "ready")) {
          try {
            await runner.check(Date.now());
          } catch (e) {
            runner.report(e);
          }
        }
        await cx.sleep(5000);
      }
    });
    cx.spawn(async () => {
      for (;;) {
        const [action, id, revision] = (await host.nextCommand()).split(":");
        if (action !== "now" || host.shared("layout") !== "main") continue;
        try {
          const { rules } = await store.read();
          const rule = rules.find((r) => r.id === id && r.revision === revision && r.trigger.kind !== "pr");
          if (!rule) throw new Error("Task changed. Reopen it and try again.");
          await runner.launch(rule, null, Date.now());
        } catch (e) {
          runner.report(e);
        }
      }
    });
  }
  render() {
    return div().size_full();
  }
}
