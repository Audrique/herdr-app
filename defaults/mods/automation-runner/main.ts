// One zero-height main-layout owner, independent of both utility panels.
import type { AsyncContext } from "gpui-kit";
import { View, div } from "gpui-kit";
import {
  appHome,
  checking,
  exec,
  hc,
  machines,
  nextCommand,
  notify,
  readTextFile,
  shared,
  spaces,
  terminals,
  writeTextFile,
} from "herdr";
import { blockOptions } from "./shared/desktop/host-options.js";
import { Rules } from "./shared/automations/rules.js";
import { Runner, ready } from "./runner.js";

export default class AutomationRunner extends View {
  init(_props: unknown, cx: AsyncContext) {
    if (checking() || !blockOptions().background) {
      return;
    }
    const host = { appHome, exec, hc, machines, notify, readTextFile, shared, spaces, terminals, writeTextFile };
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
        const [action, id, revision, extra] = (await nextCommand()).split(":");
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
