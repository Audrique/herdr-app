use crate::components::registry::{SlotSpecs, Slots};
use crate::materialize::motion::apply_motion;
use crate::materialize::operations::resolve_ops;
use crate::materialize::{Behavior, RenderNode, element_id};
use crate::view::spec::{Component, SpecArena, SpecId};
use gpui::{AnyElement, App, StyleRefinement, Window};

pub(super) fn build(
    source: &RenderNode<'_>,
    component: &Component,
    open: Option<bool>,
    specs: &SlotSpecs,
    window: &mut Window,
    cx: &mut App,
) -> Slots {
    let slots = specs
        .iter()
        .filter(|(name, _)| needs_element(component, name, open))
        .map(|(name, slot)| (*name, source.element(*slot, window, cx)))
        .collect();
    if !matches!(
        component,
        Component::Collapsible
            | Component::Popover(_)
            | Component::HoverCard(_)
            | Component::Popup(_)
    ) {
        warn_unread_slots(&slots, component.name());
    }
    slots
}

fn needs_element(component: &Component, name: &str, open: Option<bool>) -> bool {
    match component {
        // Registered factories and typed parents consume descriptions directly.
        Component::Registered(_)
        | Component::NumberInput(_)
        | Component::Avatar
        | Component::AccordionItem => false,
        Component::Collapsible => open == Some(true),
        // The trigger always stays mounted. Native state controls an unspecified popover.
        Component::Popover(_) if name == "content" => open != Some(false),
        _ => true,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_collapsible_does_not_materialize_its_content_slot() {
        for open in [None, Some(false)] {
            assert!(!needs_element(&Component::Collapsible, "content", open));
        }
        assert!(needs_element(
            &Component::Collapsible,
            "content",
            Some(true)
        ));
        assert!(needs_element(&Component::Div, "content", None));
    }

    #[test]
    fn a_controlled_popover_can_skip_its_content_but_never_its_trigger() {
        let popover = Component::Popover("actions".into());
        for open in [None, Some(true), Some(false)] {
            assert!(needs_element(&popover, "trigger", open));
            assert_eq!(
                needs_element(&popover, "content", open),
                open != Some(false)
            );
        }
    }

    #[test]
    fn typed_parents_build_their_own_slots_once() {
        assert!(!needs_element(&Component::Avatar, "image", None));
        assert!(!needs_element(
            &Component::AccordionItem,
            "panel",
            Some(true)
        ));
        assert!(!needs_element(&Component::NumberInput(1), "step_up", None));
    }
}
