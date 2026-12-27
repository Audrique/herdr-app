use super::checked_milliseconds;
use super::placement::{anchor_from_name, dock_action, is_dock_command};
use crate::materialize::Behavior;
use crate::runtime::value::Bridged;
use gpui::{MouseButton, NavigationDirection, Pixels, SharedString};
use std::time::Duration;

fn whole_count(args: &[Bridged]) -> Option<usize> {
    args.first()
        .and_then(|value| value.as_f32().ok())
        .map(|count| count.max(0.0) as usize)
}

fn milliseconds(args: &[Bridged]) -> Option<Duration> {
    args.first()
        .and_then(|value| value.as_f32().ok())
        .and_then(|ms| checked_milliseconds(f64::from(ms)))
}

pub(in crate::materialize) fn apply_behavior(
    behavior: &mut Behavior,
    name: &str,
    args: &[Bridged],
) {
    let flag = args.first().map(Bridged::is_truthy);
    if is_dock_command(name) {
        match dock_action(name, args) {
            Some(action) => behavior.dock_commands.push(action),
            None => tracing::error!(
                "`{name}` did not name a container in a dock area; the command is dropped"
            ),
        }
        return;
    }
    match name {
        "accessibility_label" => {
            behavior.accessibility_label = args
                .first()
                .and_then(|value| value.as_str().ok())
                .map(SharedString::from);
        }
        "aria_level" => {
            behavior.aria_level = args
                .first()
                .and_then(|value| value.as_f32().ok())
                .map(|level| level.max(1.0) as usize);
        }
        "keep_mounted" => behavior.keep_mounted = flag.unwrap_or(true),
        "key_context" => {
            behavior.key_context = args
                .first()
                .and_then(|value| value.as_str().ok())
                .map(SharedString::from);
        }
        "id" => {
            behavior.key = args
                .first()
                .and_then(|value| value.as_str().ok())
                .map(SharedString::from);
        }
        "drag_paths" => {
            behavior.drag_paths = args
                .first()
                .and_then(|v| v.as_str().ok())
                .and_then(|v| serde_json::from_str(v).ok());
        }
        "href" => {
            behavior.href = args
                .first()
                .and_then(|value| value.as_str().ok())
                .map(SharedString::from);
        }
        "disabled" => behavior.disabled = flag.unwrap_or(true),
        "selectable" => behavior.selectable = Some(flag.unwrap_or(true)),
        "highlight_range" => match (args.first(), args.get(1), args.get(2)) {
            (Some(Bridged::Number(start)), Some(Bridged::Number(end)), Some(color))
                if *start >= 0.0 && start <= end =>
            {
                match color.as_color() {
                    Ok(color) => {
                        behavior
                            .text_highlights
                            .push((*start as usize, *end as usize, color))
                    }
                    Err(error) => tracing::warn!("highlight_range ignored: {error}"),
                }
            }
            _ => tracing::warn!("highlight_range(start, end, color) ignored: bad offsets"),
        },
        "scrollable" => behavior.text_scrollable = Some(flag.unwrap_or(true)),
        "raw_html" => behavior.raw_html = Some(flag.unwrap_or(true)),
        "selected" => behavior.selected = flag.unwrap_or(true),
        "checked" => behavior.checked = flag.unwrap_or(true),
        "value" => behavior.value = args.first().and_then(|value| value.as_f32().ok()),
        "indeterminate" => behavior.indeterminate = flag.unwrap_or(true),
        "pressed" => behavior.pressed = flag.unwrap_or(true),
        "start" => behavior.start = flag.unwrap_or(true),
        "overflow_scroll" => {
            behavior.scroll_x = true;
            behavior.scroll_y = true;
        }
        "overflow_x_scroll" => behavior.scroll_x = true,
        "overflow_y_scroll" => behavior.scroll_y = true,
        "overflow_scrollbar" => {
            behavior.scroll_x = true;
            behavior.scroll_y = true;
            behavior.scrollbar = true;
        }
        "overflow_x_scrollbar" => {
            behavior.scroll_x = true;
            behavior.scrollbar = true;
        }
        "overflow_y_scrollbar" => {
            behavior.scroll_y = true;
            behavior.scrollbar = true;
        }
        "mode" => {
            // Only an explicit mode is recorded: unset means the theme's own
            // projection, which is what the rest of the application follows.
            behavior.scrollbar_mode =
                args.first()
                    .and_then(|value| value.as_str().ok())
                    .and_then(|value| match value {
                        "scrolling" => Some(gpui_base::ScrollbarMode::Scrolling),
                        "hover" => Some(gpui_base::ScrollbarMode::Hover),
                        "always" => Some(gpui_base::ScrollbarMode::Always),
                        _ => None,
                    });
        }
        "scroll_size" => {
            // Both halves or neither: one axis sized by the script and the
            // other by the scroll area is a thumb that lies about one of them.
            let width = args.first().and_then(|value| value.as_f32().ok());
            let height = args.get(1).and_then(|value| value.as_f32().ok());
            if let (Some(width), Some(height)) = (width, height) {
                behavior.scroll_size = Some(gpui::size(gpui::px(width), gpui::px(height)));
            }
        }
        "viewport_from_layout" => behavior.viewport_from_layout = true,
        "controls_right" => behavior.controls_right = true,
        "panel_visible" => behavior.visible = Some(flag.unwrap_or(true)),
        "panel_size" => {
            behavior.panel_size = args
                .first()
                .and_then(|value| value.as_f32().ok())
                .map(gpui::px);
        }
        "size_range" => {
            // The floor is required and the ceiling optional, because that is
            // the shape of the constraint: a panel always has a minimum — base's
            // own is `PANEL_MIN_SIZE` — and usually no maximum at all.
            if let Some(min) = args.first().and_then(|value| value.as_f32().ok()) {
                let max = args.get(1).and_then(|value| value.as_f32().ok());
                behavior.size_range = Some(gpui::px(min)..max.map_or(Pixels::MAX, gpui::px));
            }
        }
        "set_position" => {
            // Both halves or neither: "tab 2 of" announces nothing a reader
            // can place, so a malformed pair is dropped rather than halved.
            let position = args.first().and_then(|value| value.as_f32().ok());
            let size = args.get(1).and_then(|value| value.as_f32().ok());
            if let (Some(position), Some(size)) = (position, size) {
                behavior.position_in_set = Some((position as usize, size as usize));
            }
        }
        "axis" => {
            // Only an explicit value is recorded: each grouping container has
            // its own default orientation, and substituting one of ours would
            // be a choice base did not make.
            behavior.axis = args
                .first()
                .and_then(|value| value.as_str().ok())
                .and_then(|value| match value {
                    "horizontal" => Some(gpui::Axis::Horizontal),
                    "vertical" => Some(gpui::Axis::Vertical),
                    _ => None,
                });
        }
        // A handle crosses the bridge as a JavaScript number, which is exact
        // to 53 bits — the layout `EntityHandle` was chosen for. Anything else
        // reaching here is a host bug, and dropping it is what makes the
        // element fall back to base's own keyed focus rather than track a
        // handle nobody named.
        // Same shape as `track_focus` below, and same reasoning: a handle
        // crosses as a JavaScript number, and anything else reaching here is a
        // host bug. Dropping it leaves the list on the scroll position keyed by
        // its own name, which still scrolls — it just cannot be driven from the
        // script.
        "track_scroll" => {
            behavior.virtual_scroll = match args.first() {
                Some(Bridged::Number(handle)) if *handle >= 0.0 && handle.fract() == 0.0 => {
                    Some(*handle as crate::runtime::entities::EntityHandle)
                }
                _ => None,
            };
        }
        "with_item_to_measure_index" => {
            behavior.item_to_measure_index = args
                .first()
                .and_then(|value| value.as_f32().ok())
                .filter(|index| *index >= 0.0 && index.fract() == 0.0)
                .map(|index| index as usize);
        }
        "track_focus" => {
            behavior.focus_handle = match args.first() {
                Some(Bridged::Number(handle)) if *handle >= 0.0 && handle.fract() == 0.0 => {
                    Some(*handle as crate::runtime::entities::EntityHandle)
                }
                _ => None,
            };
        }
        "content_focus_handle" => {
            behavior.content_focus_handle = match args.first() {
                Some(Bridged::Number(handle)) if *handle >= 0.0 && handle.fract() == 0.0 => {
                    Some(*handle as crate::runtime::entities::EntityHandle)
                }
                _ => None,
            };
        }
        "tab_index" => {
            behavior.tab_index = args
                .first()
                .and_then(|value| value.as_f32().ok())
                .map(|index| index as isize);
        }
        "tab_stop" => behavior.tab_stop = Some(flag.unwrap_or(true)),
        "role" => {
            behavior.role = args
                .first()
                .and_then(|value| value.as_str().ok())
                .and_then(crate::materialize::a11y::role_from_name);
        }
        "aria_selected" => behavior.aria_selected = Some(flag.unwrap_or(true)),
        "aria_active_descendant" => behavior.aria_active_descendant = true,
        "row_count" => behavior.row_count = whole_count(args),
        "column_count" => behavior.column_count = whole_count(args),
        "open" => behavior.open = Some(flag.unwrap_or(true)),
        "default_open" => behavior.default_open = flag.unwrap_or(true),
        "overlay_closable" => behavior.overlay_closable = Some(flag.unwrap_or(true)),
        // Only an explicit value is recorded, as with `axis`: a popover anchors
        // top-left and a hover card top-center, and substituting one of ours
        // would be a choice base did not make.
        "anchor" => {
            behavior.anchor = args
                .first()
                .and_then(|value| value.as_str().ok())
                .and_then(anchor_from_name);
        }
        "frame_budget" => behavior.frame_budget = milliseconds(args),
        "mouse_button" => {
            behavior.mouse_button =
                args.first()
                    .and_then(|value| value.as_str().ok())
                    .and_then(|value| match value {
                        "left" => Some(MouseButton::Left),
                        "right" => Some(MouseButton::Right),
                        "middle" => Some(MouseButton::Middle),
                        "back" => Some(MouseButton::Navigate(NavigationDirection::Back)),
                        "forward" => Some(MouseButton::Navigate(NavigationDirection::Forward)),
                        _ => None,
                    });
        }
        "tooltip" => {
            behavior.tooltip = args
                .first()
                .and_then(|value| value.as_str().ok())
                .map(SharedString::from);
        }
        "open_delay" => behavior.open_delay = milliseconds(args),
        "close_delay" => behavior.close_delay = milliseconds(args),
        _ => tracing::error!("unhandled component method `{name}` reached materialize"),
    }
}
