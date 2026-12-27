//! Scripts compose and style slider parts. GPUI updates the value during a drag
//! without invoking JavaScript, so each frame positions the thumb and fill from
//! live state. The indicator alone records the bounds for pointer conversion.
//! Build the fill here because a script child arrives with its style sealed.

use crate::materialize::MaterializeParts;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Axis, IntoElement as _, Position, Refineable as _, StyleRefinement,
    Styled as _, div, relative,
};
use gpui_base::{Slider, SliderIndicator, SliderThumb, SliderTrack};

use crate::{
    materialize::{
        Behavior, Children, StateStyles, finish, warn_ignored_key, warn_unhonoured_a11y,
        with_active_and_focus, with_hover,
    },
    quickjs::ShellRuntime,
    runtime::entities::EntityHandle,
    view::spec::{Component, SpecArena, SpecId},
};

pub(in crate::materialize) fn warn_without_indicator(
    arena: &SpecArena,
    node: SpecId,
    handle: EntityHandle,
) {
    if records_bounds(arena, node, handle) {
        return;
    }
    tracing::warn!(
        "this Slider has no SliderIndicator under it, so nothing records the box pointer \
         positions are measured against: pressing or dragging it divides by a zero-sized box \
         and leaves the value stuck, with nothing on screen to say so. Nest a SliderIndicator \
         built from the same state inside the SliderTrack"
    );
}

/// The behavior root. It announces the value and owns the release; it draws
/// nothing.
///
/// Its identity is the state's, so `id()` has nowhere to go.
pub(in crate::materialize) fn slider(
    runtime: &Rc<ShellRuntime>,
    handle: EntityHandle,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_ignored_key(&behavior, "Slider");
    // The root builds its own accessibility node — `Role::Slider`, the value,
    // the bounds of the value, the orientation and the increment and decrement
    // actions — and has no builder to override any of it.
    warn_unhonoured_a11y(&behavior, "Slider", &[]);
    let Some(state) = runtime.entities().slider(handle) else {
        tracing::error!("slider handle {handle} is no longer live");
        return div().into_any_element();
    };

    // `Slider` is a `RenderOnce` over a `Div` and implements neither
    // `InteractiveElement` nor `StatefulInteractiveElement`, so a state style
    // here has nowhere to land. As with `Switch`, saying so beats dropping it
    // without a word.
    warn_unstateful(&states, "Slider", "SliderTrack");

    let slider = Slider::new(&state)
        .axis(axis(&behavior))
        .disabled(behavior.disabled);
    finish(slider, refinement, children)
}

/// The press and drag surface. It records nothing and draws nothing.
pub(in crate::materialize) fn slider_track(
    runtime: &Rc<ShellRuntime>,
    handle: EntityHandle,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_ignored_key(&behavior, "SliderTrack");
    warn_unhonoured_a11y(&behavior, "SliderTrack", &[]);
    let Some(state) = runtime.entities().slider(handle) else {
        tracing::error!("slider handle {handle} is no longer live");
        return div().into_any_element();
    };

    // `SliderTrack` is interactive but not stateful: hover lands on it, the
    // other two have no element identity to hang on.
    if states.active.is_some() || states.focus.is_some() {
        tracing::warn!(
            "`active` and `focus` styles on a SliderTrack are ignored: it has no stable element \
             identity of its own. Put them on the SliderIndicator inside it"
        );
    }

    let track = SliderTrack::new(&state)
        .axis(axis(&behavior))
        .disabled(behavior.disabled);
    let track = with_hover(track, &states);
    finish(track, refinement, children)
}

/// The groove, and the one part that records the geometry.
///
/// It must span the whole travel of the slider: the bounds it records are what
/// every pointer position is divided by, so an indicator sized to the value
/// would make the value its own scale.
pub(in crate::materialize) fn slider_indicator(
    runtime: &Rc<ShellRuntime>,
    handle: EntityHandle,
    parts: Box<MaterializeParts>,
    cx: &App,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_ignored_key(&behavior, "SliderIndicator");
    warn_unhonoured_a11y(&behavior, "SliderIndicator", &[]);
    let Some(state) = runtime.entities().slider(handle) else {
        tracing::error!("slider handle {handle} is no longer live");
        return div().into_any_element();
    };

    let percentage = state.read(cx).percentage();
    let indicator = SliderIndicator::new(&state);
    let indicator = with_hover(indicator, &states);
    let indicator = with_active_and_focus(indicator, &states);

    // The fill goes in before the ordinary children, so a thumb nested here
    // paints over it rather than under it. The description cannot say where
    // among its children the script wanted it, and this is the only order a
    // slider is ever drawn in.
    let mut all: Children = Children::new();
    if let Some(fill) = behavior.range_style.clone() {
        let mut element = div();
        element.style().refine(&fill);
        span(
            element.style(),
            axis(&behavior),
            percentage.start,
            percentage.end,
        );
        all.push(element.into_any_element());
    }
    all.extend(children);
    finish(indicator, refinement, all)
}

/// The knob. Its position along the axis is written here, from the state.
///
/// Unlike the other three, `id()` is honoured: the two thumbs of a range slider
/// are built from one state, so the handle cannot tell them apart, and a script
/// animating one of them needs a name to hang the motion on.
pub(in crate::materialize) fn slider_thumb(
    runtime: &Rc<ShellRuntime>,
    handle: EntityHandle,
    parts: Box<MaterializeParts>,
    cx: &App,
) -> AnyElement {
    let MaterializeParts {
        mut refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_unhonoured_a11y(&behavior, "SliderThumb", &[]);
    let Some(state) = runtime.entities().slider(handle) else {
        tracing::error!("slider handle {handle} is no longer live");
        return div().into_any_element();
    };

    let percentage = state.read(cx).percentage();
    let along = if behavior.start {
        percentage.start
    } else {
        percentage.end
    };
    pin(&mut refinement, axis(&behavior), along);

    let thumb = SliderThumb::new(&state)
        .axis(axis(&behavior))
        .start(behavior.start)
        .disabled(behavior.disabled);
    let thumb = with_hover(thumb, &states);
    let thumb = with_active_and_focus(thumb, &states);
    finish(thumb, refinement, children)
}

/// The axis a part was told it is on.
///
/// Each part is told separately, as it is in Rust: the axis is a builder on the
/// root, the track and the thumb rather than something the root hands down. All
/// four default to horizontal, so a vertical slider says so on each of them.
fn axis(behavior: &Behavior) -> Axis {
    behavior.axis.unwrap_or(Axis::Horizontal)
}

/// Spans a box between two percentages of its parent, along one axis.
///
/// The cross axis is filled only when the declaration left it open, so a script
/// that wants a fill thinner than its groove can still say so — but the axis
/// the value runs along is not negotiable.
///
/// Vertically the range grows from the bottom, which is what makes a vertical
/// slider read as "more is up", and is why the start of the range is the bottom
/// inset rather than the top one.
fn span(refinement: &mut StyleRefinement, axis: Axis, start: f32, end: f32) {
    refinement.position = Some(Position::Absolute);
    match axis {
        Axis::Horizontal => {
            refinement.inset.left = Some(relative(start).into());
            refinement.inset.right = Some(relative(1. - end).into());
            if refinement.size.height.is_none() {
                refinement.size.height = Some(relative(1.).into());
            }
        }
        Axis::Vertical => {
            refinement.inset.bottom = Some(relative(start).into());
            refinement.inset.top = Some(relative(1. - end).into());
            if refinement.size.width.is_none() {
                refinement.size.width = Some(relative(1.).into());
            }
        }
    }
}

/// Pins a box to one percentage of its parent, along one axis.
///
/// Only the near edge, because the thumb has a size of its own: setting both
/// insets and a width over-constrains the box, and which of the three wins is
/// not something a script should have to know. The far inset is dropped for the
/// same reason — the position along the axis is not the script's to set, so a
/// leftover `right(...)` would be a silent fight with this.
fn pin(refinement: &mut StyleRefinement, axis: Axis, along: f32) {
    refinement.position = Some(Position::Absolute);
    match axis {
        Axis::Horizontal => {
            refinement.inset.left = Some(relative(along).into());
            refinement.inset.right = None;
        }
        Axis::Vertical => {
            refinement.inset.bottom = Some(relative(along).into());
            refinement.inset.top = None;
        }
    }
}

/// Reports state styles on a part that cannot carry any.
fn warn_unstateful(states: &StateStyles, component: &str, instead: &str) {
    if states.hover.is_some() || states.active.is_some() || states.focus.is_some() {
        tracing::warn!(
            "state styles on a {component} are ignored: it is not an interactive element. Put \
             them on the {instead} inside it"
        );
    }
}

// Only ordinary children belong to this slider. Slot elements can render elsewhere.
fn records_bounds(arena: &SpecArena, node: SpecId, handle: EntityHandle) -> bool {
    let Some(node) = arena.node(node) else {
        return false;
    };
    matches!(node.component(), Some(Component::SliderIndicator(found)) if *found == handle)
        || node
            .children()
            .iter()
            .any(|child| records_bounds(arena, *child, handle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slider_without_its_own_indicator_is_detected() {
        // Built bottom-up, the way a script builds one: a node that has been
        // attached can no longer be given children.
        let slider = |indicator: Option<EntityHandle>| {
            let mut arena = SpecArena::new();
            let track = arena.push(Component::SliderTrack(7));
            if let Some(handle) = indicator {
                let indicator = arena.push(Component::SliderIndicator(handle));
                arena.attach(track, indicator).unwrap();
            }
            let root = arena.push(Component::Slider(7));
            arena.attach(root, track).unwrap();
            records_bounds(&arena, root, 7)
        };

        assert!(!slider(None), "a track alone records nothing");
        assert!(
            !slider(Some(9)),
            "another slider's indicator records another slider's bounds, which \
             leaves this one exactly as stuck"
        );
        assert!(slider(Some(7)));
    }

    /// The fill spans the value; the thumb sits on one end of it.
    #[test]
    fn geometry_is_written_along_the_axis_the_part_was_given() {
        let mut horizontal = StyleRefinement::default();
        span(&mut horizontal, Axis::Horizontal, 0.25, 0.75);
        assert_eq!(horizontal.position, Some(Position::Absolute));
        assert_eq!(horizontal.inset.left, Some(relative(0.25).into()));
        assert_eq!(horizontal.inset.right, Some(relative(0.25).into()));
        assert_eq!(horizontal.size.height, Some(relative(1.).into()));
        assert_eq!(horizontal.inset.top, None);

        // A declared thickness is a style, so it survives; the two insets along
        // the axis are geometry, so they do not.
        let mut declared = StyleRefinement::default();
        declared.size.height = Some(gpui::px(4.).into());
        declared.inset.left = Some(relative(0.9).into());
        span(&mut declared, Axis::Horizontal, 0.0, 0.5);
        assert_eq!(declared.size.height, Some(gpui::px(4.).into()));
        assert_eq!(declared.inset.left, Some(relative(0.0).into()));

        // Vertically the range grows from the bottom.
        let mut vertical = StyleRefinement::default();
        span(&mut vertical, Axis::Vertical, 0.25, 0.75);
        assert_eq!(vertical.inset.bottom, Some(relative(0.25).into()));
        assert_eq!(vertical.inset.top, Some(relative(0.25).into()));
        assert_eq!(vertical.size.width, Some(relative(1.).into()));

        // The thumb takes the near edge alone, and gives up the far one: it has
        // a size of its own, so two insets and a width would over-constrain it.
        let mut thumb = StyleRefinement::default();
        thumb.inset.right = Some(relative(0.1).into());
        pin(&mut thumb, Axis::Horizontal, 0.4);
        assert_eq!(thumb.position, Some(Position::Absolute));
        assert_eq!(thumb.inset.left, Some(relative(0.4).into()));
        assert_eq!(thumb.inset.right, None);
    }
}
