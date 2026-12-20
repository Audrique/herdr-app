import type { AsyncContext } from "gpui-kit";
import { Panel } from "./panel.js";

export default class Automations extends Panel {
  init(_props: unknown, cx: AsyncContext) {
    this.setup("automations", cx);
  }
}
