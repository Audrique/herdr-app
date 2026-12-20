import { Panel } from "./panel.js";

export default class Automations extends Panel {
  init(_props, cx) {
    this.setup("automations", cx);
  }
}
