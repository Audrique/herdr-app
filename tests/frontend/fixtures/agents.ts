import type { AgentList } from "../../../defaults/mods/sheet-side/agents/list.ts";
import { mountInstalled } from "./mount";
import { Element, element } from "./elements";

type TestList = Omit<AgentList, "rows"> & {
  rows(theme: object, rail: boolean): Array<Element>;
};

export function sidebarAgents<Host extends object>(globals: object, cx: Host, props: object = {}) {
  return mountInstalled<TestList, Host>(
    "mods/sheet-side/agents/list.js",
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
      override: (id) =>
        id === "./shared/input/field-outline.js" ? { fieldOutline: () => (node: Element) => node } : undefined,
    },
  );
}
