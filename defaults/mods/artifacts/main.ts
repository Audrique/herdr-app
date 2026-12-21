import type { AsyncContext } from "gpui-kit";
import { Panel } from "./panel.js";

export default class Artifacts extends Panel {
  init(_props: unknown, cx: AsyncContext) {
    this.setup("artifacts", cx);
  }
}
