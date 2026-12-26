import type { PullRow } from "../../../../types/pulls.js";
import { location } from "../../review/drafts.js";
import type { RowActions } from "../controls.js";
import { row } from "../controls.js";
import type { PageOf } from "../navigation.js";
import { paragraphs, prose } from "../text.js";

export function deliveryRows(panel: RowActions, page: PageOf<"deliver">): Array<PullRow> {
  const { pr } = page;

  return [
    row("Cancel", (cx) => panel.back(cx)),
    row(
      page.target ? `Send to ${page.target.name}` : `Post review on #${pr.number}`,
      (cx) => panel.deliver(page, cx),
      `${page.drafts.length} local comment${page.drafts.length === 1 ? "" : "s"}`,
    ),
    ...(page.target
      ? [
          prose(`${page.target.name} · ${page.target.address} · ${page.target.cwd ?? "Current tab"}`),
          prose("Ask this agent to address all comments. Drafts stay local."),
        ]
      : [prose(`Publish one review on ${pr.url} at ${pr.headRefOid.slice(0, 7)}. Published drafts will be removed.`)]),
    ...page.drafts.flatMap((d) => [{ heading: location(d.anchor), id: `where:${d.id}` }, ...paragraphs(d.body, d.id)]),
  ];
}

export function agentRows(panel: RowActions, page: PageOf<"agents">): Array<PullRow> {
  if (!panel.visit) {
    return [];
  }

  return [
    row("Cancel", (cx) => panel.back(cx)),
    prose(
      `Start in ${panel.visit.cwd} with ${page.drafts.length} local note${page.drafts.length === 1 ? "" : "s"}. Drafts stay here. No checkout or GitHub post.`,
    ),
    ...page.agents.map((agent) =>
      row(
        `Start ${agent.name}`,
        (cx) => panel.start(page, agent, cx),
        null,
        null,
        `agent:${JSON.stringify([agent.key, agent.run])}`,
      ),
    ),
    ...(!page.agents.length ? [prose("No installed agents found.")] : []),
    ...page.drafts.flatMap((d) => [{ heading: location(d.anchor) }, prose(d.body)]),
  ];
}
