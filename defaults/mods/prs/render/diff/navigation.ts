import type { Theme } from "../../../../frontend.js";
import { fileOffset, availableFiles } from "../../github/files.js";
import type { PageOf } from "../../pages/navigation.js";
import { VISUAL_ACCENT } from "../../shared/input/visual-lines.js";
import type { Frame, Navigation, PanelControls } from "../controls.js";
import { actionButton, hints, shortcut, tooltip } from "../controls.js";
import { h_flex } from "gpui-base";
import { div } from "gpui-kit";

export function renderFileStrip(panel: PanelControls, page: PageOf<"diff">, t: Theme, keys: Navigation) {
  const { parent, file, pr } = page;
  const position = fileOffset(parent.n, parent.files.indexOf(file)) + 1;
  const total = availableFiles(pr.changedFiles);
  const step = (by: -1 | 1, title: string, enabled: boolean) =>
    enabled
      ? actionButton(panel, `pr-file-${by}`, title, (cx) => panel.changes.stepFile(page, by, cx), t).tooltip(
          by < 0 ? tooltip("Previous file", keys?.previous) : tooltip("Next file", keys?.next),
        )
      : div().px(6).text_color(t.dim).child(title);
  const previous = panel.narrow ? "←" : "Prev";
  const next = panel.narrow ? "→" : "Next";
  const files = `Files  ${position}/${total}`;
  return h_flex()
    .px(5)
    .py(2)
    .items_center()
    .flex_none()
    .gap(2)
    .text_size(11)
    .border_b(1)
    .border_color(t.border)
    .child(
      actionButton(
        panel,
        "pr-browse-files",
        shortcut(keys?.files, files) || files,
        (cx) => panel.changes.browse(page, "browse-files", cx),
        t,
      )
        .font_semibold()
        .text_color(page.browsing !== undefined ? t.accent : t.foreground)
        .tooltip(tooltip("Browse changed files", keys?.files)),
    )
    .child(step(-1, shortcut(keys?.previous, previous) || previous, position > 1))
    .child(step(1, keys?.next ? `${next}  ${keys.next}` : next, position < total))
    .child(div().flex_1().min_w(0).truncate().text_right().text_color(t.muted).child(`#${pr.number}`))
    .when(page.hunks.length > 1, (el) =>
      el
        .child(
          actionButton(
            panel,
            "pr-prev-hunk",
            shortcut(keys?.before, "↑") || "↑",
            (cx) => panel.changes.stepHunk(page, -1, cx),
            t,
          ).tooltip(tooltip("Previous hunk", keys?.before)),
        )
        .child(
          actionButton(
            panel,
            "pr-next-hunk",
            keys?.after ? `↓ ${keys.after}` : "↓",
            (cx) => panel.changes.stepHunk(page, 1, cx),
            t,
          ).tooltip(tooltip("Next hunk", keys?.after)),
        ),
    );
}

export function renderDiffHints(
  panel: PanelControls,
  page: PageOf<"diff">,
  t: Theme,
  { keys, desktop }: Pick<Frame, "keys" | "desktop">,
) {
  const visual = page.visual !== undefined;
  const selected = page.rows[page.at];
  const code = !!selected?.anchor && !page.control;
  const pick = page.control === "back" ? "Back" : page.control ? "Select" : selected?.threads ? "Thread" : "";
  const cancel = shortcut(keys?.cancel, "Cancel");
  return h_flex()
    .flex_none()
    .px(10)
    .h(28)
    .items_center()
    .text_size(11)
    .gap(6)
    .text_color(visual ? VISUAL_ACCENT : t.muted)
    .when(visual, (el) =>
      el.child(
        div()
          .flex_none()
          .px(5)
          .py(2)
          .rounded(4)
          .font_semibold()
          .bg(VISUAL_ACCENT)
          .text_color(t.canvas)
          .child("VISUAL LINE"),
      ),
    )
    .child(
      div()
        .min_w(0)
        .flex_1()
        .truncate()
        .child(
          page.browsing !== undefined
            ? panel.typing
              ? hints(shortcut(desktop?.submit ?? "Enter", "Open"), shortcut(desktop?.cancel ?? "Esc", "Navigate"))
              : panel.narrow
                ? hints(shortcut(keys?.type, "Filter"), shortcut(keys?.pick, "Open"), shortcut(keys?.cancel, "Back"))
                : hints(
                    shortcut(keys?.move, "Move"),
                    shortcut(keys?.type, "Filter"),
                    shortcut(keys?.pick, "Open"),
                    cancel,
                  )
            : visual
              ? panel.narrow
                ? shortcut(keys?.move, "Extend")
                : hints(shortcut(keys?.move, "Extend"), cancel)
              : hints(
                  code ? shortcut(keys?.visual, "Select") : pick ? shortcut(keys?.pick, pick) : "",
                  shortcut(keys?.pan, page.control ? "Toolbar" : "Pan"),
                ),
        ),
    )
    .when(page.browsing === undefined && code, (el) =>
      el.child(
        actionButton(
          panel,
          "pr-comment",
          shortcut(keys?.comment, "Comment") || "Comment",
          (cx) => {
            if (panel.current(page)) {
              panel.visual(page, "comment", cx);
            }
          },
          t,
        ).text_color(visual ? VISUAL_ACCENT : t.accent),
      ),
    );
}
