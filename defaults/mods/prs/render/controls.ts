import type { Shared, Theme } from "../../../frontend.js";
import type { FileChange, PullRow } from "../../../types/pulls.js";
import type { ChangeNavigator } from "../pages/changes/navigation.js";
import type { Action } from "../pages/controls.js";
import type { NewPage, Page, PageOf, PageControl } from "../pages/navigation.js";
import type { PullSession, Visit } from "../session/pulls.js";
import type { Utility } from "../shared/desktop/utility.js";
import type { InputState, ScrollHandle, TextareaState, VirtualListScrollHandle } from "gpui-base";
import type { Context } from "gpui-kit";
import { div } from "gpui-kit";

export type Navigation = Shared["whistle"]["navigation"];

export const shortcut = (key: string | undefined, action: string) => (key ? `${key}  ${action}` : "");

export const tooltip = (action: string, key?: string) => (key ? `${action} · ${key}` : action);

export const hints = (...actions: Array<string>) => actions.filter(Boolean).join("  ·  ");

export function fileMark(file: FileChange, t: Theme) {
  const status = file.status === "removed" ? "D" : file.status[0]?.toUpperCase();
  const color = status === "D" ? t.ansi1 : status === "A" ? t.ansi2 : t.muted;
  return div().w(14).flex_none().text_size(10).font_bold().text_color(color).child(status);
}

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
  cardScroll(page: Page): VirtualListScrollHandle;
  readonly lines: VirtualListScrollHandle;
  readonly fileScroll: VirtualListScrollHandle;
  readonly scroll: ScrollHandle;
  readonly popupScroll: ScrollHandle;
  rows(page: Page): Array<PullRow>;
  readonly input: TextareaState;
  readonly commitTitle: InputState;
  readonly commitBody: TextareaState;
  readonly linkInput: InputState;
  readonly fileInput: InputState;
  reveal: boolean;
  short?: boolean;
  narrow?: boolean;
  columnWidth?: number;
  patchWidth?: number;
  current(page: NewPage | null): boolean;
  back(cx: Context): void;
  dismissMerge(page: Page, cx: Context): void;
  leaveInput(cx: Context): void;
  pick(page: Page, target: string | number, cx: Context): void;
  reviewPage(page: Page, cx: Context): void;
  activateControl(page: Page, id: PageControl, cx: Context): void;
  readonly changes: Pick<
    ChangeNavigator,
    "browse" | "stepHunk" | "stepFile" | "chooseFile" | "turnBatch" | "fileColumn" | "fileCount"
  >;
  pan(page: PageOf<"diff">, x: number, cx: Context): void;
  visual(page: PageOf<"diff">, key: string, cx: Context): void;
}

export interface Frame {
  page: Page | null;
  visit?: Visit;
  rows: Array<PullRow>;
  view: Shared["nix-whistle.pr-view"] | null;
  sessionColor?: string;
  previous?: number;
  keys: Navigation;
  desktop: Shared["whistle"]["desktop"];
}
