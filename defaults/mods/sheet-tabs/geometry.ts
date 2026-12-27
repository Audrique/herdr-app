import type { window } from "herdr";
import type { LayoutNode } from "../../frontend.js";

export const TAB_HEIGHT = 35;

export function stripGeometry(
  w: ReturnType<typeof window>,
  root: LayoutNode | null,
  sidebar: LayoutNode | null,
  width: number | undefined,
  zoom: number,
  controls: ReadonlyArray<{ width: number }>,
) {
  // Old saved rails and a dragged-narrow sidebar can be smaller than the window buttons.
  const lightsPadding =
    w?.platform === "macos" && w.titlebar === "none" && !w.fullscreen && root?.traffic_lights
      ? Math.max(0, (root.traffic_lights[0] + 64) / zoom - (sidebar?.hidden ? 0 : (sidebar?.size?.px ?? 0)))
      : 0;
  const windows = w?.platform === "windows";
  const rowWidth = (width ?? Infinity) / zoom;
  const captions = w?.buttons ? 3 * (windows ? 28 : 22) + 2 * 8 + 16 : 0;
  const restore = sidebar?.hidden ? 28 : 0;
  const compact = rowWidth - Math.max(11, lightsPadding) - 12 - captions - restore - 28 < 90;
  const left = Math.max(compact ? 4 : 11, lightsPadding);
  const right = compact ? 4 : 12;
  const captionWidth = w?.buttons && compact ? 3 * 20 + 2 * 4 : captions;
  const tabRoom = rowWidth - left - right - restore - captionWidth - 28;
  // Keep room for the active tab before giving any of it to the panels.
  const panelWidths = controls.reduce((width, control) => width + control.width, 0);
  const headingWidth = 64;
  const panelRoom = tabRoom - 110;
  // Use square buttons before hiding the strip. Keep the active tab's
  // space even when all utilities are enabled.
  const iconWidth = Math.max(18, Math.min(32, Math.floor(panelRoom / Math.max(1, controls.length))));
  const iconWidths = controls.length * iconWidth;
  const panelIcons = panelRoom >= iconWidths;
  const showHeading = controls.length > 0 && panelRoom >= iconWidths + headingWidth;
  const panelLabels = panelRoom >= panelWidths + headingWidth;
  const tabWidth =
    tabRoom - (showHeading ? headingWidth : 0) - (panelLabels ? panelWidths : panelIcons ? iconWidths : 0);
  const narrowTab = tabWidth < 145;

  return {
    windows,
    left,
    right,
    compact,
    iconWidth,
    panelIcons,
    showHeading,
    headingWidth,
    panelLabels,
    tabWidth,
    narrowTab,
  };
}
