mod behavior;
pub(crate) mod placement;
pub(super) use behavior::apply_behavior;

use crate::components::registry::{Children, SlotSpecs};
use crate::materialize::motion::timeline::Loop;
use crate::materialize::motion::{Motion, MotionPolicy, MotionProperty, set_motion};
use crate::materialize::{Behavior, StateStyles, style};
use crate::runtime::value::Bridged;
use crate::view::spec::{SpecArena, SpecId, SpecNode, SpecOp};
use gpui::{MouseButton, NavigationDirection, StyleRefinement};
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

pub(super) fn checked_milliseconds(ms: f64) -> Option<Duration> {
    ms.is_finite()
        .then(|| Duration::try_from_secs_f64(ms.max(0.0) / 1000.0).ok())
        .flatten()
}

/// Trigger and content slots own the visible surfaces of an anchored popup.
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
