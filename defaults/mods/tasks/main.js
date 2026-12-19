import { Panel } from "./panel.js";

export default class ScheduledTasks extends Panel {
  init(_props, cx) {
    this.setup("tasks", cx);
  }
}
