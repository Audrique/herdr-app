use crate::materialize::Behavior;
use crate::runtime::value::{Bridged, checked_milliseconds};
use crate::{runtime::placement::anchor_from_name, view::spec::methods::Property};
use gpui::{Pixels, SharedString};
use std::time::Duration;

fn milliseconds(args: &[Bridged]) -> Option<Duration> {
    let Bridged::Number(ms) = args.first()? else {
        return None;
    };
    checked_milliseconds(*ms)
}

pub(in crate::materialize) fn apply_behavior(
    behavior: &mut Behavior,
    name: Property,
    args: &[Bridged],
) {
    let first = args.first();
    let text = || first.and_then(|value| value.as_str().ok());
    let string = || text().map(SharedString::from);
    let flag = first.is_none_or(Bridged::is_truthy);
    match name {
        Property::AccessibilityLabel => {
            behavior.accessibility_label = string();
        }
        Property::AriaLevel => {
            behavior.aria_level = first
                .and_then(Bridged::finite_number)
                .map(|level| level.max(1.0) as usize);
        }
        Property::KeepMounted => behavior.keep_mounted = flag,
        Property::KeyContext => {
            behavior.key_context = string();
        }
        Property::Id => {
            behavior.key = string();
        }
        Property::DragPaths => {
            behavior.drag_paths = args
                .first()
                .and_then(|v| v.as_str().ok())
                .and_then(|v| serde_json::from_str(v).ok());
        }
        Property::Href => {
            behavior.href = string();
        }
        Property::Disabled => behavior.disabled = flag,
        Property::Selectable => behavior.selectable = Some(flag),
        Property::HighlightRange => match (args.first(), args.get(1), args.get(2)) {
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
        Property::Scrollable => behavior.text_scrollable = Some(flag),
        Property::RawHtml => behavior.raw_html = Some(flag),
        Property::MarkdownImages => behavior.markdown_images = Some(flag),
        Property::Selected => behavior.selected = flag,
        Property::Checked => behavior.checked = flag,
        Property::Value => behavior.value = first.and_then(Bridged::finite_number),
        Property::Indeterminate => behavior.indeterminate = flag,
        Property::Pressed => behavior.pressed = flag,
        Property::Start => behavior.start = flag,
        Property::OverflowScroll => {
            behavior.scroll_x = true;
            behavior.scroll_y = true;
        }
        Property::OverflowXScroll => behavior.scroll_x = true,
        Property::OverflowYScroll => behavior.scroll_y = true,
        Property::OverflowScrollbar => {
            behavior.scroll_x = true;
            behavior.scroll_y = true;
            behavior.scrollbar = true;
        }
        Property::OverflowXScrollbar => {
            behavior.scroll_x = true;
            behavior.scrollbar = true;
        }
        Property::OverflowYScrollbar => {
            behavior.scroll_y = true;
            behavior.scrollbar = true;
        }
        Property::Mode => {
            behavior.scrollbar_mode = text().and_then(|value| match value {
                "scrolling" => Some(gpui_base::ScrollbarMode::Scrolling),
                "hover" => Some(gpui_base::ScrollbarMode::Hover),
                "always" => Some(gpui_base::ScrollbarMode::Always),
                _ => None,
            });
        }
        Property::ScrollSize => {
            let width = first.and_then(Bridged::finite_number);
            let height = args.get(1).and_then(Bridged::finite_number);
            if let (Some(width), Some(height)) = (width, height) {
                behavior.scroll_size = Some(gpui::size(gpui::px(width), gpui::px(height)));
            }
        }
        Property::ViewportFromLayout => behavior.viewport_from_layout = true,
        Property::ControlsRight => behavior.controls_right = true,
        Property::PanelVisible => behavior.visible = Some(flag),
        Property::PanelSize => {
            behavior.panel_size = first.and_then(Bridged::finite_number).map(gpui::px);
        }
        Property::SizeRange => {
            if let Some(min) = first.and_then(Bridged::finite_number) {
                let max = args.get(1).and_then(Bridged::finite_number);
                behavior.size_range = Some(gpui::px(min)..max.map_or(Pixels::MAX, gpui::px));
            }
        }
        Property::SetPosition => {
            behavior.position_in_set = first
                .and_then(Bridged::count)
                .zip(args.get(1).and_then(Bridged::count));
        }
        Property::Axis => {
            behavior.axis = text().and_then(|value| match value {
                "horizontal" => Some(gpui::Axis::Horizontal),
                "vertical" => Some(gpui::Axis::Vertical),
                _ => None,
            });
        }
        Property::TrackScroll => behavior.virtual_scroll = first.and_then(Bridged::unsigned),
        Property::WithItemToMeasureIndex => {
            behavior.item_to_measure_index = first.and_then(Bridged::count)
        }
        Property::TrackFocus => behavior.focus_handle = first.and_then(Bridged::unsigned),
        Property::ContentFocusHandle => {
            behavior.content_focus_handle = first.and_then(Bridged::unsigned)
        }
        Property::TabIndex => behavior.tab_index = first.and_then(Bridged::tab_index),
        Property::TabStop => behavior.tab_stop = Some(flag),
        Property::Role => {
            behavior.role = text().and_then(crate::components::a11y::role_from_name);
        }
        Property::AriaSelected => behavior.aria_selected = Some(flag),
        Property::AriaActiveDescendant => behavior.aria_active_descendant = true,
        Property::RowCount => behavior.row_count = first.and_then(Bridged::count),
        Property::ColumnCount => behavior.column_count = first.and_then(Bridged::count),
        Property::Open => behavior.open = Some(flag),
        Property::DefaultOpen => behavior.default_open = flag,
        Property::OverlayClosable => behavior.overlay_closable = Some(flag),
        Property::Anchor => {
            behavior.anchor = text().and_then(anchor_from_name);
        }
        Property::FrameBudget => behavior.frame_budget = milliseconds(args),
        Property::MouseButton => {
            behavior.mouse_button = text().and_then(crate::components::mouse::parse)
        }
        Property::Tooltip => {
            behavior.tooltip = string();
        }
        Property::OpenDelay => behavior.open_delay = milliseconds(args),
        Property::CloseDelay => behavior.close_delay = milliseconds(args),
    }
}
