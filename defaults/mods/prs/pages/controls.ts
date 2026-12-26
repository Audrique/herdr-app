import type { Anchor, Detail, Draft, FileChange } from "../../../types/pulls.js";
import type { github } from "../github/client.js";
import type { PullAction } from "../github/mutations.js";
import type { PullSession, Visit } from "../session.js";
import type { Agent, NewPage, Page, PageOf } from "./navigation.js";
import type { AsyncContext, Context } from "gpui-kit";

export type Action = (cx: Context) => void;

export type PageUpdate = Promise<void | Partial<NewPage>>;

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
  back(cx: Context): void;
  refresh(cx: Context): void;
  show(page: NewPage, cx: Context): void;
  load(page: NewPage, cx: Context, request: Request): void;
  open(number: number, cx: Context, refresh?: boolean): void;
  linkForm(cx: Context): void;
  link(page: PageOf<"link">, cx: Context, value?: string): void;
  switchTab(page: Page, tab: number, cx: Context): void;
  files(pr: Detail, n: number, cx: Context): void;
  diff(parent: PageOf<"files">, file: FileChange, cx: Context): void;
  edit(pr: Detail, cx: Context, anchor?: Anchor | null, existing?: Draft): void;
  agents(pr: Detail, drafts: Array<Draft>, cx: Context): void;
  jump(page: PageOf<"review">, anchor: Anchor, cx: Context): void;
  start(page: PageOf<"agents">, agent: Pick<Agent, "run">, cx: Context): void;
  deliver(page: PageOf<"deliver">, cx: Context): void;
  post(page: PageOf<"confirm">, cx: Context): void;
  confirmAction(operation: PullAction, cx: Context): void;
  publish(page: PageOf<"confirm-action">, cx: Context): void;
  submitBatch(page: PageOf<"batch">, cx: Context): void;
}
