import type { Context, AsyncContext, Element } from "gpui-kit";
import type { FolderWatch } from "herdr";
import type { Theme } from "../../../frontend.js";
import type { Rule } from "../../../types/automations.js";
import type { ArchivePage, Brief } from "../../../types/artifacts.js";
import type { Draft } from "../rule-form.js";
import { ListSelection } from "../../input/selection.js";

export type Action = (cx: Context) => void;
export interface Row {
  id: string;
  title?: string;
  action?: Action | null;
  tag?: string;
  note?: string | null;
  text?: string;
  draw?: (theme: Theme) => Element;
  input?: boolean;
  cycle?: (step: number) => void;
}
interface Frame {
  title: string;
  parent?: Page;
  busy?: boolean;
  loading?: symbol;
  readError?: string;
  error?: string | null;
  at: number;
  selection: ListSelection<Row>;
}
export interface Form extends Frame, Draft {
  kind: "form";
}
export interface Archive extends Frame {
  kind: "archive";
  taskId?: string;
  data?: ArchivePage;
  dirty: boolean;
  watch?: FolderWatch;
}
export type Page = Frame &
  (
    | { kind: "list" }
    | Form
    | { kind: "days"; parent: Form }
    | { kind: "options"; choices: Array<Row> }
    | { kind: "detail"; id: string }
    | Archive
    | { kind: "brief"; report: Brief }
    | { kind: "delete"; rule: Rule }
    | { kind: "result"; text: string }
  );
export type Work = (current: () => boolean | undefined, cx: AsyncContext) => Promise<Page | void>;

export const row = (id: string, title: string, action: Action | null, note?: string | null, tag?: string) => ({
  id,
  title,
  action,
  note,
  tag,
});
export const page = <K extends Page["kind"]>(kind: K, title: string, parent?: Page) => ({
  kind,
  title,
  parent,
  at: 0,
  selection: new ListSelection<Row>((item) => item.id),
});

export interface PageOwner {
  readonly page: Page;
  shown(): boolean | undefined;
}

interface Read<T> {
  read: () => Promise<T>;
  ready: (value: T, cx: AsyncContext) => boolean;
  failed?: () => void;
}

// Going back can restore the same page object. The in-flight read belongs
// to one visit and must never publish over a later visit or a manual change.
export function readPage<T>(panel: PageOwner, cx: Context, work: Read<T>) {
  const p = panel.page;
  if (p.busy || p.loading || !panel.shown()) {
    return;
  }
  const token = Symbol();
  p.loading = token;
  const current = () => p.loading === token && panel.shown();
  cx.spawn(async (cx) => {
    try {
      if (!current()) {
        return;
      }
      const result = await work.read();
      if (current()) {
        const changed = work.ready(result, cx);
        if (changed || p.readError) {
          p.readError = undefined;
          cx.notify();
        }
      }
    } catch (error) {
      if (current()) {
        p.readError = String(error);
        work.failed?.();
        cx.notify();
      }
    } finally {
      if (p.loading === token) {
        p.loading = undefined;
      }
    }
  });
}
