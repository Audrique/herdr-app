// The bar: draws what ui.js's model says the bar shows, and nothing else.

import type { Color, Size } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { Bar } from "../../types/whistle.js";
import { div } from "gpui-kit";
import { h_flex } from "gpui-base";

function contrastingInk(color: Color | undefined) {
  if (!color || !/^#[\da-f]{6}$/i.test(color)) {
    return null;
  }
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = Number.parseInt(color.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  const luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  // Black and white have equal contrast at this luminance.
  return luminance >= 0.179 ? "#000000" : "#ffffff";
}

// onSize reports the bar's drawn size so the hints box can dock on it.
export function renderBar(
  vm: Bar,
  t: Theme,
  onSize: (size: Size) => void,
  compact = false,
  openGuide?: () => void,
  resumeTyping?: () => void,
) {
  const fill = vm.color && (t[vm.color] ?? vm.color);
  const ink = contrastingInk(fill);
  const row = h_flex()
    .id("whistle-ui")
    .size_full()
    .bg(ink && fill ? fill : t.chrome)
    .items_center()
    .gap(10)
    .text_size(11.5)
    .on_size_change(onSize);
  const marker = vm.marker
    ? div()
        .flex_none()
        .pr(10)
        .text_color(ink ?? t.blocked)
        .child(vm.marker)
    : div();
  if (vm.problem) {
    return row.px(10).child(div().flex_1().min_w(0).truncate().text_color(t.blocked).child(vm.problem));
  }
  if (!vm.badge) {
    return row
      .pl(10)
      .child(
        div()
          .flex_1()
          .min_w(0)
          .truncate()
          .text_color(t.muted)
          .child(vm.label ?? ""),
      )
      .child(marker);
  }
  const badge = h_flex().id("whistle-ui-mode").h_full().px(10).flex_none().items_center().font_bold();
  const badgeStyle = ink
    ? badge.text_color(ink)
    : vm.badge === "WHISTLE"
      ? badge.bg(t.accent).text_color(t.accent_foreground)
      : badge.border_1().border_color(t.accent).text_color(t.accent);
  return (
    row
      .child(badgeStyle.child(vm.badge))
      .when(!!resumeTyping, (el) =>
        el.child(
          div()
            .id("whistle-resume-typing")
            .flex_none()
            .cursor_pointer()
            .px(6)
            .py(2)
            .rounded(4)
            .bg(ink ?? t.accent)
            .text_color(ink && fill ? fill : t.accent_foreground)
            .font_semibold()
            .tooltip("Your typing shortcut is unavailable. Return to the selected terminal.")
            .on_click(() => resumeTyping?.())
            .child("Resume typing"),
        ),
      )
      .child(
        div()
          .flex_1()
          .min_w(0)
          .truncate()
          .text_color(ink ?? t.muted)
          .child(vm.label),
      )
      .when(!!vm.shortcuts && !!openGuide, (el) =>
        el.child(
          div()
            .id("whistle-shortcuts")
            .cursor_pointer()
            .on_click(() => openGuide?.())
            .flex_none()
            .px(8)
            .py(3)
            .rounded(4)
            .hover((el) => el.bg(t.hover).text_color(t.foreground))
            .font_semibold()
            .text_color(ink ?? t.accent)
            .tooltip(`Show Whistle shortcuts · ${vm.shortcutLabel ?? "?"}`)
            .child(compact ? (vm.shortcutLabel ?? "?") : `${vm.shortcutLabel ?? "?"}  Shortcuts`),
        ),
      )
      // Config problems: a short marker at the end; the settings list them.
      .child(marker)
  );
}
