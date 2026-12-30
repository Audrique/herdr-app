import type { PullRow } from "../../../types/pulls.js";
import type { Recipient } from "../review/delivery.js";
import type { RowActions } from "./controls.js";
import type { Page } from "./navigation.js";
import { mergeParent, pageStatus } from "./navigation.js";
import { row } from "./controls.js";
import { batchRows } from "./merge/batch.js";
import { confirmationRows } from "./merge/confirmation.js";
import { mergeRows } from "./merge/options.js";
import { fileRows } from "./changes/list.js";
import { linkRows, listRows } from "./pulls/list.js";
import { overviewRows } from "./pulls/overview.js";
import { githubLink, stackRebaseRows, stackRows } from "./pulls/stack.js";
import { conversationRows } from "./review/conversation.js";
import { agentRows, deliveryRows } from "./review/delivery.js";
import { confirmDraftRows, editorRows, reviewRows } from "./review/drafts.js";

export function pageRows(
  panel: RowActions,
  page: Page,
  editKey: () => string | undefined,
  recipient: () => Recipient | null,
): Array<PullRow> {
  if (page.kind === "confirm-action" && mergeParent(page) && (page.result || page.error)) {
    const target = page.operation.layers.at(-1);
    return target && page.result?.status !== "merged" && page.result?.status !== "rebased"
      ? [githubLink(panel, target)]
      : [];
  }
  switch (pageStatus(page)) {
    case "progress":
    case "loading":
      return [];
    case "return":
      if (page.kind === "merge" && page.stackHeading) {
        return stackRebaseRows(panel, page);
      }
      return mergeParent(page) ? [] : [row("Go back", (cx) => panel.back(cx))];
    case "retry":
      return [row("Retry", (cx) => panel.refresh(cx))];
    case undefined:
      break;
  }
  switch (page.kind) {
    case "ready":
      return [];
    case "list":
      return listRows(panel);
    case "batch":
      return batchRows(panel, page);
    case "detail":
      return overviewRows(panel, page);
    case "stack":
      return stackRows(panel, page);
    case "merge":
      return [...mergeRows(panel, page), ...stackRebaseRows(panel, page)];
    case "confirm-action":
      return confirmationRows(panel, page);
    case "link":
      return linkRows(panel, page, editKey());
    case "conversation":
      return conversationRows(panel, page);
    case "files":
      return fileRows(panel, page);
    case "diff":
      return page.rows;
    case "edit":
      return editorRows(panel, page, editKey());
    case "confirm":
      return confirmDraftRows(panel, page);
    case "review":
      return reviewRows(panel, page, recipient());
    case "deliver":
      return deliveryRows(panel, page);
    case "agents":
      return agentRows(panel, page);
  }
}
