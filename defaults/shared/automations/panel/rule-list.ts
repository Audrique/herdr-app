import type { PageOwner } from "./pages.js";
import { readPage } from "./pages.js";
import type { Context } from "gpui-kit";
import type { Rule } from "../../../types/automations.js";
import type { Rules } from "../rules.js";

export class RuleList {
  private snapshot: { rules: Array<Rule>; raw?: string | null };

  constructor(rules: Array<Rule> = []) {
    this.snapshot = { rules };
  }

  get items() {
    return this.snapshot.rules;
  }

  update(id: string, value?: Rule) {
    const rules = this.items.slice();
    const index = rules.findIndex((item) => item.id === id);
    if (value) {
      rules[index < 0 ? rules.length : index] = value;
    } else if (index >= 0) {
      rules.splice(index, 1);
    }
    // A local edit has no matching raw snapshot until the next successful read.
    this.snapshot = { rules };
  }

  refresh(panel: PageOwner, cx: Context, store: Pick<Rules, "read">) {
    readPage(panel, cx, {
      read: () => store.read(),
      ready: (snapshot) => {
        if (this.snapshot.raw === snapshot.raw) {
          return false;
        }
        this.snapshot = snapshot;
        return true;
      },
    });
  }
}
