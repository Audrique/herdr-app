mod behavior;
pub(super) use behavior::apply_behavior;

use super::{Children, SlotSpecs};
use crate::components::style;
use crate::materialize::motion::timeline::Loop;
use crate::materialize::motion::{Motion, MotionPolicy, MotionProperty, set_motion};
use crate::materialize::{Behavior, StateStyles};
use crate::runtime::value::{Bridged, checked_milliseconds};
use crate::view::spec::methods::{ChromeHook, Event, MotionMethod, MouseEvent, StateStyle};
use crate::view::spec::{SpecArena, SpecId, SpecNode, SpecOp};
use gpui::StyleRefinement;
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
                match style::apply_param(name, std::slice::from_ref(args), refinement.clone()) {
                    Ok(next) => refinement = next,
                    Err(error) => {
                        // Argument coercion already ran when the op was
                        // recorded, so reaching here means a host bug rather
                        // than a script error. Keep the frame renderable.
                        tracing::error!("style `{name}` failed during materialize: {error}");
                    }
                }
            }
            SpecOp::Motion(MotionMethod::Transition, args) => {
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
            SpecOp::Motion(MotionMethod::Spring, args) => {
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
            SpecOp::Motion(MotionMethod::Spin, args) => {
                if let [Bridged::Number(ms)] = args.as_slice() {
                    behavior.spin = Some(ms.max(100.0));
                }
            }
            SpecOp::Motion(MotionMethod::Frames, args) => {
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
            SpecOp::Motion(MotionMethod::Loop, args) => {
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
            SpecOp::Property(name, args) => apply_behavior(&mut behavior, *name, args),
            // The path builder reads these in order, with the final drawing bounds.
            SpecOp::Path(..) => {}
            SpecOp::Dock(action) => behavior.dock_commands.push(*action),
            SpecOp::StateStyle(name, node) => {
                let resolved = resolve_state(arena, *node);
                match name {
                    StateStyle::Hover => states.hover = Some(resolved),
                    StateStyle::Active => states.active = Some(resolved),
                    StateStyle::Focus => states.focus = Some(resolved),
                    StateStyle::RangeStyle => behavior.range_style = Some(resolved),
                    StateStyle::CellStyle => behavior.cell_style = Some(resolved),
                    StateStyle::CellActiveStyle => behavior.cell_active_style = Some(resolved),
                    StateStyle::CaretStyle => behavior.caret_style = Some(resolved),
                }
            }
            SpecOp::Callback(name, id) => match name {
                Event::Click => behavior.on_click = Some(*id),
                Event::LinkClick => behavior.on_link_click = Some(*id),
                Event::SelectionChange => behavior.on_selection_change = Some(*id),
                Event::MouseMove => behavior.on_mouse_move = Some(*id),
                Event::WindowMouseMove => behavior.on_window_mouse_move = Some(*id),
                Event::Hover => behavior.on_hover = Some(*id),
                Event::KeyDown => behavior.on_key_down = Some(*id),
                Event::KeyUp => behavior.on_key_up = Some(*id),
                Event::ModifiersChanged => behavior.on_modifiers_changed = Some(*id),
                Event::MouseDownOut => behavior.on_mouse_down_out = Some(*id),
                Event::Drop => behavior.on_drop = Some(*id),
                Event::ScrollWheel => behavior.on_scroll_wheel = Some(*id),
                Event::Pinch => behavior.on_pinch = Some(*id),
                Event::ItemClick => behavior.on_item_click = Some(*id),
                Event::ItemSecondaryClick => behavior.on_item_secondary_click = Some(*id),
                Event::Resize => behavior.on_resize = Some(*id),
                Event::SizeChange => behavior.on_size_change = Some(*id),
                Event::Change => behavior.on_change = Some(*id),
                Event::Token => behavior.token = Some(*id),
                Event::TokenClick => behavior.on_token_click = Some(*id),
                Event::TokenHover => behavior.on_token_hover = Some(*id),
                Event::Confirm => behavior.on_confirm = Some(*id),
                Event::Dismiss => behavior.on_dismiss = Some(*id),
                Event::Step => behavior.on_step = Some(*id),
                Event::OpenChange => behavior.on_open_change = Some(*id),
            },
            SpecOp::Chrome(name, id) => match name {
                ChromeHook::TabBar => behavior.dock_chrome.tab_bar = Some(*id),
                ChromeHook::EmptyGroup => behavior.dock_chrome.empty_group = Some(*id),
                ChromeHook::DropIndicator => behavior.dock_chrome.drop_indicator = Some(*id),
                ChromeHook::Dock => behavior.dock_chrome.dock = Some(*id),
            },
            SpecOp::Mouse(name, button, id) => match name {
                MouseEvent::Down => behavior.on_mouse_down.push((*button, *id)),
                MouseEvent::Up => behavior.on_mouse_up.push((*button, *id)),
                MouseEvent::WindowUp => behavior.on_window_mouse_up.push((*button, *id)),
            },
            SpecOp::ActionCallback(id, callback) => {
                behavior.on_action.push((id.clone(), *callback))
            }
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
                if let Ok(next) =
                    style::apply_param(name, std::slice::from_ref(args), refinement.clone())
                {
                    refinement = next;
                }
            }
            _ => {}
        }
    }
    refinement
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
