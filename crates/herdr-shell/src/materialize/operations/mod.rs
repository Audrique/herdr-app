pub(crate) mod placement;
use placement::{anchor_from_name, dock_action, is_dock_command};

use crate::components::registry::{Children, SlotSpecs};
use crate::materialize::motion::timeline::Loop;
use crate::materialize::motion::{Motion, MotionPolicy, MotionProperty, set_motion};
use crate::materialize::{Behavior, StateStyles, style};
use crate::runtime::value::Bridged;
use crate::view::spec::{SpecArena, SpecId, SpecNode, SpecOp};
use gpui::{MouseButton, NavigationDirection, Pixels, SharedString, StyleRefinement};
use smallvec::SmallVec;
use std::time::Duration;

pub(in crate::materialize) fn resolve_ops(
    arena: &SpecArena,
    node: &SpecNode,
) -> (
    StyleRefinement,
    Behavior,
    StateStyles,
    SmallVec<[Motion; 2]>,
    SlotSpecs,
) {
    let mut refinement = StyleRefinement::default();
    let mut behavior = Behavior::default();
    let mut states = StateStyles::default();
    let mut motions = SmallVec::new();
    let mut slots = SlotSpecs::new();

    for op in node.ops() {
        match op {
            SpecOp::NullaryStyle(index) => {
                refinement = style::apply_nullary(*index, refinement);
            }
            SpecOp::ParamStyle(name, args) => {
                match style::apply_param(name, args, refinement.clone()) {
                    Ok(next) => refinement = next,
                    Err(error) => {
                        // Argument coercion already ran when the op was
                        // recorded, so reaching here means a host bug rather
                        // than a script error. Keep the frame renderable.
                        tracing::error!("style `{name}` failed during materialize: {error}");
                    }
                }
            }
            SpecOp::Method("transition", args) => {
                if let [
                    Bridged::Str(property),
                    Bridged::Number(duration),
                    Bridged::Number(delay),
                    Bridged::Str(easing),
                ] = args.as_slice()
                    && let Some(property) = MotionProperty::parse(property)
                {
                    set_motion(
                        &mut motions,
                        Motion {
                            property,
                            policy: MotionPolicy::Transition {
                                duration: checked_milliseconds(*duration).unwrap_or(Duration::ZERO),
                                delay: checked_milliseconds(*delay).unwrap_or(Duration::ZERO),
                                easing: easing.clone(),
                            },
                        },
                    );
                }
            }
            SpecOp::Method("spring", args) => {
                if let [
                    Bridged::Str(property),
                    Bridged::Number(response),
                    Bridged::Number(damping),
                    Bridged::Number(epsilon),
                ] = args.as_slice()
                    && let Some(property) = MotionProperty::parse(property)
                {
                    set_motion(
                        &mut motions,
                        Motion {
                            property,
                            policy: MotionPolicy::Spring {
                                response: checked_milliseconds(*response).unwrap_or(Duration::ZERO),
                                damping: *damping as f32,
                                epsilon: *epsilon as f32,
                            },
                        },
                    );
                }
            }
            SpecOp::Method("spin", args) => {
                if let [Bridged::Number(ms)] = args.as_slice() {
                    behavior.spin = Some(ms.max(100.0));
                }
            }
            SpecOp::Method("frames", args) => {
                if let [Bridged::Number(ms), list @ ..] = args.as_slice() {
                    let list: Vec<String> = list
                        .iter()
                        .filter_map(|s| match s {
                            Bridged::Str(s) => Some(s.clone()),
                            _ => None,
                        })
                        .collect();
                    if !list.is_empty() {
                        behavior.frames = Some((ms.max(16.0), list));
                    }
                }
            }
            SpecOp::Method("loop", args) => {
                if let [
                    Bridged::Str(property),
                    Bridged::Number(from),
                    Bridged::Number(to),
                    Bridged::Number(period),
                    Bridged::Str(easing),
                ] = args.as_slice()
                    && let Some(property) = MotionProperty::parse(property)
                {
                    behavior.loops.retain(|l| l.property != property);
                    behavior.loops.push(Loop {
                        property,
                        from: *from as f32,
                        to: *to as f32,
                        period: period.max(100.0),
                        easing: easing.clone(),
                    });
                }
            }
            SpecOp::Method(name, args) => {
                if !matches!(
                    *name,
                    "move_to"
                        | "line_to"
                        | "curve_to"
                        | "cubic_bezier_to"
                        | "arc_to"
                        | "close"
                        | "dash_array"
                ) {
                    apply_behavior(&mut behavior, name, args)
                }
            }
            SpecOp::StateStyle(name, node) => {
                let resolved = resolve_state(arena, *node);
                match *name {
                    "hover" => states.hover = Some(resolved),
                    "active" => states.active = Some(resolved),
                    "focus" => states.focus = Some(resolved),
                    // Not a runtime state at all: the one style from which
                    // a component draws a box of its own. It rides the same op
                    // because what it collects is a refinement built from the
                    // ordinary style methods, which is what a state style is.
                    "range_style" => behavior.range_style = Some(resolved),
                    // The three an `OtpInput` draws its own boxes from. Same
                    // op, same reason: what they collect is a refinement built
                    // from the ordinary style methods.
                    "cell_style" => behavior.cell_style = Some(resolved),
                    "cell_active_style" => behavior.cell_active_style = Some(resolved),
                    "caret_style" => behavior.caret_style = Some(resolved),
                    other => tracing::error!("unhandled state style `{other}`"),
                }
            }
            SpecOp::Callback(name, id) => match *name {
                "on_click" => behavior.on_click = Some(*id),
                "on_link_click" => behavior.on_link_click = Some(*id),
                "on_selection_change" => behavior.on_selection_change = Some(*id),
                "on_mouse_move" => behavior.on_mouse_move = Some(*id),
                "on_window_mouse_move" => behavior.on_window_mouse_move = Some(*id),
                "on_window_mouse_up_left" => {
                    behavior.on_window_mouse_up.push((MouseButton::Left, *id))
                }
                "on_window_mouse_up_right" => {
                    behavior.on_window_mouse_up.push((MouseButton::Right, *id))
                }
                "on_window_mouse_up_middle" => {
                    behavior.on_window_mouse_up.push((MouseButton::Middle, *id))
                }
                "on_window_mouse_up_back" => behavior
                    .on_window_mouse_up
                    .push((MouseButton::Navigate(NavigationDirection::Back), *id)),
                "on_window_mouse_up_forward" => behavior
                    .on_window_mouse_up
                    .push((MouseButton::Navigate(NavigationDirection::Forward), *id)),
                "on_hover" => behavior.on_hover = Some(*id),
                "on_key_down" => behavior.on_key_down = Some(*id),
                "on_key_up" => behavior.on_key_up = Some(*id),
                "on_modifiers_changed" => behavior.on_modifiers_changed = Some(*id),
                // The button is carried in the op name rather than beside it:
                // `SpecOp::Callback` is a `&'static str` and a handle, and
                // three fixed names cost nothing next to widening every op to
                // carry an argument only these four use.
                "on_mouse_down_left" => behavior.on_mouse_down.push((MouseButton::Left, *id)),
                "on_mouse_down_right" => behavior.on_mouse_down.push((MouseButton::Right, *id)),
                "on_mouse_down_middle" => behavior.on_mouse_down.push((MouseButton::Middle, *id)),
                "on_mouse_up_left" => behavior.on_mouse_up.push((MouseButton::Left, *id)),
                "on_mouse_up_right" => behavior.on_mouse_up.push((MouseButton::Right, *id)),
                "on_mouse_up_middle" => behavior.on_mouse_up.push((MouseButton::Middle, *id)),
                // HERDR: the mouse's side buttons.
                "on_mouse_down_back" => behavior
                    .on_mouse_down
                    .push((MouseButton::Navigate(NavigationDirection::Back), *id)),
                "on_mouse_down_forward" => behavior
                    .on_mouse_down
                    .push((MouseButton::Navigate(NavigationDirection::Forward), *id)),
                "on_mouse_up_back" => behavior
                    .on_mouse_up
                    .push((MouseButton::Navigate(NavigationDirection::Back), *id)),
                "on_mouse_up_forward" => behavior
                    .on_mouse_up
                    .push((MouseButton::Navigate(NavigationDirection::Forward), *id)),
                "on_mouse_down_out" => behavior.on_mouse_down_out = Some(*id),
                "on_drop" => behavior.on_drop = Some(*id),
                "on_scroll_wheel" => behavior.on_scroll_wheel = Some(*id),
                "on_pinch" => behavior.on_pinch = Some(*id),
                "on_resize" => behavior.on_resize = Some(*id),
                "on_size_change" => behavior.on_size_change = Some(*id),
                "on_change" => behavior.on_change = Some(*id),
                "token" => behavior.token = Some(*id),
                "on_token_click" => behavior.on_token_click = Some(*id),
                "on_token_hover" => behavior.on_token_hover = Some(*id),
                "on_step" => behavior.on_step = Some(*id),
                "on_open_change" => behavior.on_open_change = Some(*id),
                "on_confirm" => behavior.on_confirm = Some(*id),
                "on_dismiss" => behavior.on_dismiss = Some(*id),
                "on_item_click" => behavior.on_item_click = Some(*id),
                "on_item_secondary_click" => behavior.on_item_secondary_click = Some(*id),
                "tab_bar" => behavior.dock_chrome.tab_bar = Some(*id),
                "empty_group" => behavior.dock_chrome.empty_group = Some(*id),
                "drop_indicator" => behavior.dock_chrome.drop_indicator = Some(*id),
                "dock" => behavior.dock_chrome.dock = Some(*id),
                other => tracing::error!("unhandled callback `{other}` reached materialize"),
            },
            SpecOp::ActionCallback(id, callback) => {
                behavior.on_action.push((id.clone(), *callback))
            }
            SpecOp::RegisteredMethod(_) => {}
            // Filling the same slot twice replaces it, the way a second
            // `open(...)` replaces the first: the last call in the chain is
            // what the script meant.
            SpecOp::Slot(name, slot) => match slots.iter_mut().find(|(held, _)| held == name) {
                Some(existing) => existing.1 = *slot,
                None => slots.push((*name, *slot)),
            },
        }
    }

    (refinement, behavior, states, motions, slots)
}

/// Resolves a detached state node into a refinement. Only style ops are
/// meaningful there; anything else is a script mistake already reported at the
/// call site.
fn resolve_state(arena: &SpecArena, node: SpecId) -> StyleRefinement {
    let Some(node) = arena.node(node) else {
        return StyleRefinement::default();
    };

    let mut refinement = StyleRefinement::default();
    for op in node.ops() {
        match op {
            SpecOp::NullaryStyle(index) => refinement = style::apply_nullary(*index, refinement),
            SpecOp::ParamStyle(name, args) => {
                if let Ok(next) = style::apply_param(name, args, refinement.clone()) {
                    refinement = next;
                }
            }
            _ => {}
        }
    }
    refinement
}

/// A count of rows or columns, clamped at zero.
///
/// A negative total is not a table one row shorter than it says; it is a
/// number the script computed wrongly, and announcing "row 3 of 0" is the
/// least confusing thing to do with it.
fn whole_count(args: &[Bridged]) -> Option<usize> {
    args.first()
        .and_then(|value| value.as_f32().ok())
        .map(|count| count.max(0.0) as usize)
}

/// A duration a script gave in milliseconds, clamped at zero.
///
/// Milliseconds because that is what `transition` and a toast's `timeout`
/// already take, and a script that has to remember which host call wants
/// seconds has been given two grammars for one idea.
fn milliseconds(args: &[Bridged]) -> Option<Duration> {
    args.first()
        .and_then(|value| value.as_f32().ok())
        .and_then(|ms| checked_milliseconds(f64::from(ms)))
}

pub(super) fn checked_milliseconds(ms: f64) -> Option<Duration> {
    ms.is_finite()
        .then(|| Duration::try_from_secs_f64(ms.max(0.0) / 1000.0).ok())
        .flatten()
}

/// Reports the styling and the children a component with no surface of its own
/// cannot take.
///
/// `Popover` and `HoverCard` are behavior, not boxes: neither implements
/// `Styled` or `ParentElement`, because what is on screen is the trigger and
/// the content and the script owns both. A style call here is not a style in
/// the wrong place — it is a style that disappears.
pub(super) fn warn_without_surface(
    component: &str,
    refinement: &StyleRefinement,
    states: &StateStyles,
    children: &Children,
) {
    if *refinement != StyleRefinement::default() {
        tracing::warn!(
            "styles on a {component} are ignored: it has no box of its own. Style the element \
             you gave to `trigger`, or the one you gave to `content`"
        );
    }
    if states.hover.is_some() || states.active.is_some() || states.focus.is_some() {
        tracing::warn!(
            "state styles on a {component} are ignored; put them on the element you gave to \
             `trigger`"
        );
    }
    if !children.is_empty() {
        tracing::warn!(
            "a {component} renders its `trigger` and `content` slots and nothing else, so the \
             {} ordinary children given to it are dropped",
            children.len()
        );
    }
}

/// Reports builder methods a component does not have.
///
/// Every element shares one prototype, so a delay reaches a popover and an
/// overlay reaches a hover card. Dropping the call in silence would leave a
/// popover that never opens on the right button looking like a positioning bug.
pub(super) fn warn_unsupported(component: &str, methods: &[(&str, bool)]) {
    for (method, called) in methods {
        if *called {
            tracing::warn!(
                "`{method}` is not a {component} method: base's {component} has no such builder, \
                 so the call is dropped"
            );
        }
    }
}

pub(super) fn apply_behavior(behavior: &mut Behavior, name: &str, args: &[Bridged]) {
    let flag = args.first().map(Bridged::is_truthy);
    // Before the table below, and with its own early return: a dock command
    // that failed to parse must not fall through to a name-keyed match whose
    // last arm is `accessibility_label`.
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
