import type { Theme } from "../../../../frontend.js";
import type { PageOf } from "../../pages/navigation.js";
import type { FileBrowser } from "../../pages/changes/browser.js";
import { commonDirectory } from "../../pages/changes/browser.js";
import { fileBatches } from "../../github/files.js";
import { fieldOutline } from "../../shared/input/field-outline.js";
import type { Navigation, PanelControls } from "../controls.js";
import { actionButton, shortcut } from "../controls.js";
import { FILE_HEIGHT } from "../../pages/measurements.js";
import { renderPatch } from "./patch.js";
import { Input, Scrollbar, h_flex, v_flex, v_virtual_list } from "gpui-base";
import { div } from "gpui-kit";

function renderFileFilter(
  panel: PanelControls,
  page: PageOf<"diff">,
  browser: FileBrowser,
  t: Theme,
  keys: Navigation,
) {
  const error = browser.error ?? "";
  const total = fileBatches(page.pr.changedFiles);
  const step = (by: -1 | 1, title: string) =>
    browser.pending || browser.n + by < 1 || browser.n + by > total
      ? div().px(6).text_color(t.dim).child(title)
      : actionButton(panel, `pr-batch-${by}`, title, (cx) => panel.changes.turnBatch(page, by, cx), t);
  return v_flex()
    .flex_none()
    .px(8)
    .py(4)
    .text_size(11)
    .text_color(t.muted)
    .child(
      h_flex()
        .h(30)
        .items_center()
        .gap(6)
        .px(7)
        .rounded(5)
        .border_1()
        .border_color(panel.typing ? t.accent : t.border)
        .bg(t.input)
        .child(
          div().min_w(0).flex_1().child(Input.new(panel.fileInput).w_full().text_size(12).text_color(t.foreground)),
        )
        .child(
          div()
            .flex_none()
            .text_color(browser.matches.length ? t.muted : t.ansi3)
            .child(browser.matches.length ? `${browser.matches.length} of ${browser.files.length}` : "No matches"),
        ),
    )
    .when(total > 1, (el) =>
      el.child(
        h_flex()
          .items_center()
          .justify_between()
          .child(step(-1, shortcut(keys?.left, "Prev") || "Prev"))
          .child(
            div()
              .truncate()
              .child(browser.pending ? `Loading batch ${browser.pending}…` : `Batch ${browser.n} of ${total}`),
          )
          .child(step(1, keys?.right ? `Next  ${keys.right}` : "Next")),
      ),
    )
    .when(!!error, (el) => el.child(div().truncate().tooltip(error).text_color(t.ansi3).child(error)));
}

function renderFiles(panel: PanelControls, page: PageOf<"diff">, t: Theme, directory: string) {
  const files = page.browsing?.matches ?? page.parent.files;
  const height = FILE_HEIGHT;
  const cursor = page.browsing?.at;
  const active = files.indexOf(page.file);
  const mark = fieldOutline("prs", true);
  if (page.revealFile) {
    panel.fileScroll.scroll_to_item(cursor ?? active, "center");
    page.revealFile = false;
  }
  const list = v_virtual_list(
    "pr-file-list",
    files.length,
    height,
    (i) => files[i].filename,
    (range) =>
      files.slice(range.start, range.end).map((file, i) => {
        const at = range.start + i;
        const open = active === at;
        const status = file.status === "removed" ? "D" : file.status[0]?.toUpperCase();
        const color = status === "D" ? t.ansi1 : status === "A" ? t.ansi2 : t.muted;
        return h_flex()
          .h(height)
          .px(9)
          .pr(14)
          .gap(7)
          .items_center()
          .cursor_pointer()
          .text_size(12)
          .bg(open ? `${t.accent}18` : t.canvas)
          .hover((el) => el.bg(t.hover))
          .border_l(3)
          .border_color(open ? t.accent : t.canvas)
          .tooltip(file.previous_filename ? `${file.previous_filename} → ${file.filename}` : file.filename)
          .when(at === cursor && !panel.typing, (el) => mark(el, true, 4))
          .child(div().w(14).text_size(10).font_bold().text_color(color).child(status))
          .child(
            div()
              .flex_1()
              .min_w(0)
              .truncate()
              .text_ellipsis_middle()
              .text_color(open ? t.accent : t.foreground)
              .when(open, (el) => el.font_semibold())
              .child(file.filename.slice(directory.length)),
          )
          .when(!file.patch, (el) => el.child(div().text_size(10).text_color(t.muted).child("No patch")))
          .child(div().text_size(11).text_color(t.ansi2).child(`+${file.additions}`))
          .child(div().text_size(11).text_color(t.ansi1).child(`−${file.deletions}`));
      }),
  )
    .size_full()
    .track_scroll(panel.fileScroll)
    .on_item_click((filename, cx) => panel.changes.chooseFile(page, filename, cx));
  const container = div().relative().overflow_hidden();
  if (panel.changes.fileColumn(page)) {
    container.flex_1().min_h(0);
  } else {
    container.flex_none().h(panel.changes.fileCount(page) * height);
  }
  return container.child(list).child(Scrollbar.vertical("pr-file-list").absolute().inset_0());
}

// Keep the entire height available to both virtual lists when there is
// room for a column. Resizing reuses the same file cursor and patch.
export function renderDiff(panel: PanelControls, page: PageOf<"diff">, t: Theme, keys: Navigation) {
  const column = panel.changes.fileColumn(page);
  const body = (column ? h_flex().items_stretch() : v_flex()).flex_1().min_h(0).min_w(0);
  const files = column ? v_flex().flex_none().w(column).min_h(0).border_r(1).border_color(t.border) : body;
  const directory = column ? commonDirectory(page.browsing?.files ?? page.parent.files) : "";
  if (page.browsing) {
    files.child(renderFileFilter(panel, page, page.browsing, t, keys));
  }
  if (directory) {
    files.child(
      div()
        .flex_none()
        .px(10)
        .py(5)
        .text_size(11)
        .text_color(t.muted)
        .truncate()
        .text_ellipsis_middle()
        .tooltip(directory)
        .child(directory),
    );
  }
  if (panel.changes.fileCount(page)) {
    files.child(renderFiles(panel, page, t, directory));
  }
  if (column) {
    body.child(files);
  }
  return body.child(renderPatch(panel, page, t));
}
