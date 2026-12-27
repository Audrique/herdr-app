import type { AsyncContext } from "gpui-kit";
import { Panel } from "./shared/automations/panel.js";

export default class ScheduledTasks extends Panel {
  init(_props: unknown, cx: AsyncContext) {
    this.setup("tasks", cx);
  }
}
