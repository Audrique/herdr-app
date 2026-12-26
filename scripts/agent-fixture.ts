import type { AgentList } from "../defaults/mods/sheet-side/agents.ts";
import { mountInstalled } from "./view-fixture";
import { Element, element } from "./element-fixture";

type TestList = Omit<AgentList, "rows"> & {
  rows(theme: object, rail: boolean): Array<Element>;
};

export function sidebarAgents<Host extends object>(globals: object, cx: Host, props: object = {}) {
  return mountInstalled<TestList, Host>(
    "mods/sheet-side/agents.js",
    {
      div: element,
      h_flex: element,
      v_flex: element,
      image: element,
      svg: (icon: string) => {
        const glyph = new Element();
        glyph.calls.svg = [icon];
        return glyph;
      },
      setAgentOrder() {},
      focused: () => null,
      ...globals,
    },
    {
      name: "AgentList",
      methods: ["rows", "activate", "navigate"],
      args: [cx, true, props],
      override: (id) => (id === "./field-outline.js" ? { fieldOutline: () => (node: Element) => node } : undefined),
    },
  );
}
