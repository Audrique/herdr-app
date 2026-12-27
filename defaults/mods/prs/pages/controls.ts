import type { Anchor, Detail, Draft, MergeMessage } from "../../../types/pulls.js";
import type { github } from "../github/client.js";
import type { PullAction } from "../github/mutations.js";
import type { Owner } from "../session/links.js";
import type { PullSession, Visit } from "../session/pulls.js";
import type { ChangeNavigator } from "./changes/navigation.js";
import type { Agent, NewPage, Page, PageOf, PageUpdate } from "./navigation.js";
import type { AsyncContext, Context } from "gpui-kit";

export type Action = (cx: Context) => void;

export type Request = (api: ReturnType<typeof github>, task: AsyncContext) => PageUpdate;

export const row = (
  title: string,
  action: Action | null,
  subtitle?: string | null,
  tag?: string | null,
  id = `action:${title}`,
) => ({ title, action, subtitle, tag, id });

// Keep G then Enter as the keyboard route to the header icon.
export function refreshControl(panel: RowActions, pr?: Detail) {
  return row("", (cx) => (pr ? panel.open(pr.number, cx, true) : panel.refresh(cx)), null, null, "refresh");
}

export function tabRow(panel: RowActions, page: Page) {
  return {
    id: "tabs",
    tabs: true,
    action: (cx: Context) => panel.switchTab(page, page.tab ?? (page.kind === "files" ? 0 : 1), cx),
  };
}

export interface RowActions {
  readonly session: PullSession;
  readonly page: Page | null;
  readonly visit?: Visit | null;
  readonly short?: boolean;
  owners(): Map<number, Array<Owner>>;
  resume(id: string): void;
  back(cx: Context): void;
  refresh(cx: Context): void;
  show(page: NewPage, cx: Context): void;
  load(page: NewPage, cx: Context, request: Request): void;
  open(number: number, cx: Context, refresh?: boolean): void;
  older(page: PageOf<"detail">, cx: Context): void;
  linkForm(cx: Context): void;
  link(page: PageOf<"link">, cx: Context, value?: string): void;
  switchTab(page: Page, tab: number, cx: Context): void;
  readonly changes: Pick<ChangeNavigator, "showBatch" | "openFile" | "showComment">;
  edit(pr: Detail, cx: Context, anchor?: Anchor | null, existing?: Draft): void;
  agents(pr: Detail, drafts: Array<Draft>, cx: Context): void;
  start(page: PageOf<"agents">, agent: Pick<Agent, "run">, cx: Context): void;
  deliver(page: PageOf<"deliver">, cx: Context): void;
  post(page: PageOf<"confirm">, cx: Context): void;
  focusCommit(field: keyof MergeMessage): void;
  confirmAction(operation: PullAction, cx: Context): void;
  publish(page: PageOf<"confirm-action">, cx: Context): void;
  submitBatch(page: PageOf<"batch">, cx: Context): void;
}
