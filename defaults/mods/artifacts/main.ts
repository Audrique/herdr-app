import type { AsyncContext } from "gpui-kit";
import { Panel } from "./shared/automations/panel.js";

export default class Artifacts extends Panel {
  init(_props: unknown, cx: AsyncContext) {
    this.setup("artifacts", cx);
  }
}
