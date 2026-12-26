use crate::components::registry::{SlotSpecs, Slots};
use crate::materialize::motion::apply_motion;
use crate::materialize::operations::resolve_ops;
use crate::materialize::{Behavior, element_id};
use crate::view::spec::{Component, SpecArena, SpecId};
use gpui::{AnyElement, App, StyleRefinement, Window};

pub(super) fn materializes_slots(component: &Component, behavior: &Behavior) -> bool {
    // A `NumberInput` skips them for the opposite reason a closed `Collapsible`
    // does: not because they might not be drawn, but because it reads the
    // descriptions itself. Building them here would be the same subtree built
    // twice, under the same element id.
    // An `Avatar` is here for the same reason: `Avatar::image` takes an
    // `AvatarImage`, not an element, so the slot has to be read back for its
    // path rather than handed over already built.
    // An `AccordionItem` is here for the strongest version of the reason: its
    // header and panel are concrete types, and the header's own trigger is a
    // third one under that. The whole subtree is read back rather than built.
    if matches!(
        component,
        Component::NumberInput(_) | Component::Avatar | Component::AccordionItem
    ) {
        return false;
    }
    // A `Popover` or a `HoverCard` is not here, and not by oversight: its
    // `trigger` slot is what is on screen while it is shut, so skipping its
    // slots would remove the one element that has to stay. Skipping only the
    // content needs a per-slot predicate and, for the uncontrolled case, an
    // open state this side does not hold — base owns it.
    !matches!(component, Component::Collapsible) || behavior.open.unwrap_or(false)
}

/// Concrete slots inherit motion identity. Rebuilt values have no interactivity
/// for state styles, so report those at the same point as unused nested slots.
pub(in crate::materialize) fn resolve_slot(
    arena: &SpecArena,
    slot: SpecId,
    part: &str,
    window: &mut Window,
    cx: &mut App,
) -> (StyleRefinement, Behavior, SlotSpecs) {
    let Some(node) = arena.node(slot) else {
        return (
            StyleRefinement::default(),
            Behavior::default(),
            SlotSpecs::new(),
        );
    };
    let (mut refinement, behavior, states, motions, inner) = resolve_ops(arena, node);
    apply_motion(
        element_id(slot, behavior.key.clone()),
        &motions,
        &mut refinement,
        window,
        cx,
    );
    if states.hover.is_some() || states.active.is_some() || states.focus.is_some() {
        tracing::warn!(
            "state styles on a {part} are ignored: it is rebuilt from its description as a \
             value, so there is no interactive element here for a hover or a press to land \
             on. Put them on an element around it"
        );
    }
    (refinement, behavior, inner)
}

/// Takes the `SpecId` filling `name`, for a component that resolves its own
/// slots rather than receiving them materialized.
pub(in crate::materialize) fn take_slot_spec(slots: &mut SlotSpecs, name: &str) -> Option<SpecId> {
    slots
        .iter()
        .position(|(slot, _)| *slot == name)
        .map(|index| slots.remove(index).1)
}

/// Takes the element filling `name`, leaving any other slot for its own reader.
pub(super) fn take_slot(slots: &mut Slots, name: &str) -> Option<AnyElement> {
    slots
        .iter()
        .position(|(slot, _)| *slot == name)
        .map(|index| slots.remove(index).1)
}

/// Slots nothing rendered.
///
/// Filling a slot detaches the element from the tree, so a slot the component
/// does not read is not content in the wrong place — it is content that
/// disappears, which is worth more than silence.
pub(super) fn warn_unread_slots(slots: &Slots, component: &str) {
    for (name, _) in slots.iter() {
        tracing::warn!(
            "{component} has no `{name}` slot, so the element given to it is not rendered \
             at all: a slot element is not drawn as an ordinary child"
        );
    }
}
