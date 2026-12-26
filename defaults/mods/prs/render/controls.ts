import type { Shared, Theme } from "../../../frontend.js";
import type { PullRow } from "../../../types/pulls.js";
import type { Action } from "../pages/controls.js";
import type { NewPage, Page, PageOf } from "../pages/navigation.js";
import type { PullSession, Visit } from "../session.js";
import type { Utility } from "../shared/desktop/utility.js";
import type { InputState, ScrollHandle, TextareaState, VirtualListScrollHandle } from "gpui-base";
import type { Context } from "gpui-kit";
import { div } from "gpui-kit";

export type Navigation = Shared["whistle"]["navigation"];

export const shortcut = (key: string | undefined, action: string) => (key ? `${key}  ${action}` : "");

export const tooltip = (action: string, key?: string) => (key ? `${action} · ${key}` : action);

export const hints = (...actions: Array<string>) => actions.filter(Boolean).join("  ·  ");

export function actionButton(panel: PanelControls, id: string, title: string, action: Action, t: Theme) {
  return div()
    .id(id)
    .px(panel.narrow ? 4 : 6)
    .py(4)
    .rounded(5)
    .flex_none()
    .cursor_pointer()
    .text_color(t.muted)
    .hover((el) => el.bg(t.hover).text_color(t.foreground))
    .on_click((_e, cx) => action(cx))
    .child(title);
}

export interface PanelControls {
  readonly page: Page | null;
  readonly nav: Utility;
  readonly session: PullSession;
  readonly typing?: boolean;
  readonly cards: VirtualListScrollHandle;
  readonly lines: VirtualListScrollHandle;
  readonly fileScroll: VirtualListScrollHandle;
  readonly scroll: ScrollHandle;
  readonly input: TextareaState;
  readonly linkInput: InputState;
  readonly fileInput: InputState;
  reveal: boolean;
  short?: boolean;
  narrow?: boolean;
  columnWidth?: number;
  patchWidth?: number;
  current(page: NewPage | null): boolean;
  back(cx: Context): void;
  leaveInput(cx: Context): void;
  pick(page: Page, index: number, cx: Context, clickedId?: string): void;
  reviewPage(page: Page, cx: Context): void;
  switchTab(page: Page, tab: number, cx: Context): void;
  browse(page: PageOf<"diff">, key: string, cx: Context): void;
  stepFile(page: PageOf<"diff">, by: -1 | 1, cx: Context): void;
  stepHunk(page: PageOf<"diff">, by: -1 | 1, cx: Context): void;
  chooseFile(page: PageOf<"diff">, filename: string, cx: Context): void;
  turnFiles(page: PageOf<"diff">, by: -1 | 1, cx: Context): void;
  fileColumn(page: PageOf<"diff">): number;
  fileCount(page: PageOf<"diff">): number;
  pan(page: PageOf<"diff">, x: number, cx: Context): void;
  panLimit(page: PageOf<"diff">): number;
  visual(page: PageOf<"diff">, key: string, cx: Context): void;
}

export interface Frame {
  page: Page | null;
  visit?: Visit;
  rows: Array<PullRow>;
  sessionColor?: string;
  previous?: number;
  keys: Navigation;
  desktop: Shared["whistle"]["desktop"];
}
